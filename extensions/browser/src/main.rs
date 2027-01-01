//! Browser terminal: HTTP, WebSocket, and the view bridge in one process.

mod sha1;

use desk_core::{find_or_start, location, Session, Start};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    env, fs,
    io::{BufRead, BufReader, Error, Read, Result, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "camelCase")]
enum CommandKind {
    Rename {
        kind: String,
        id: String,
        title: String,
    },
    Borders {
        save: Option<desk_core::Borders>,
    },
    Guards {
        save: Option<Value>,
    },
    Look {
        save: Option<Value>,
    },
    OpenTile,
    CloseTile,
    Focus,
    Scroll {
        rows: u16,
        delta: i32,
    },
    Wheel {
        row: u16,
        col: u16,
        lines: i32,
    },
    Mouse {
        event: desk_core::Mouse,
    },
    SendKeys {
        keys: String,
    },
    Paste {
        text: String,
    },
    Answer {
        id: String,
        choice: String,
    },
    Resize {
        rows: u16,
        cols: u16,
    },
    Split {
        direction: String,
        ssh: Option<String>,
        branch: Option<String>,
        base: Option<String>,
    },
    ClosePane,
    Zoom,
    CreateTab,
    SearchBlocks {
        query: String,
    },
    Extensions,
    ExtensionEvents {
        since: Option<u64>,
    },
    PaneReply,
    PaneRemote {
        to: Option<String>,
    },
}

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    pane: String,
    #[serde(flatten)]
    command: CommandKind,
}

type Tiles = HashMap<String, Session>;

fn ui_dir() -> PathBuf {
    if let Ok(dir) = env::var("PTYRA_BROWSER_UI") {
        return PathBuf::from(dir);
    }
    let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let beside = exe.parent().unwrap_or(Path::new(".")).join("ui");
    if beside.exists() {
        return beside;
    }
    PathBuf::from("ui")
}

/// The key is the only thing between the network and a shell: no randomness, no server.
fn random_key() -> Result<String> {
    let mut buf = [0u8; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut buf)?;
    Ok(buf.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn tailscale_ip() -> Option<String> {
    let output = Command::new("tailscale").args(["ip", "-4"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let ip = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let second: u8 = ip.split('.').nth(1)?.parse().ok()?;
    if ip.starts_with("100.") && (64..=127).contains(&second) {
        Some(ip)
    } else {
        None
    }
}

fn main() -> Result<()> {
    let binary = env::current_exe()?.with_file_name("ptyra");
    let binary = if binary.exists() {
        binary
    } else {
        PathBuf::from("ptyra")
    };
    match find_or_start(&location(), &binary)? {
        Start::Attached | Start::Started => (),
        other => return Err(Error::other(format!("{other:?}"))),
    }
    thread::spawn(hold_registration);
    let key = random_key()?;
    let mut address = "127.0.0.1".to_string();
    if env::args().any(|arg| arg == "--tailnet") {
        if let Some(ip) = tailscale_ip() {
            address = ip;
        } else {
            eprintln!("No Tailscale IPv4 address available. Using loopback.");
        }
    }
    let listener = match TcpListener::bind((address.as_str(), 0)) {
        Ok(listener) => listener,
        Err(error)
            if address != "127.0.0.1" && error.kind() == std::io::ErrorKind::AddrNotAvailable =>
        {
            eprintln!("Tailscale address unavailable. Using loopback.");
            TcpListener::bind(("127.0.0.1", 0))?
        }
        Err(error) => return Err(error),
    };
    let bound = listener.local_addr()?;
    let host = format!("{}:{}", bound.ip(), bound.port());
    eprintln!("Warning! Anyone with this link can access your shell.");
    println!("Private terminal link (keep it secret): http://{host}/#{key}");
    let ui = ui_dir();
    for stream in listener.incoming().flatten() {
        let key = key.clone();
        let host = host.clone();
        let ui = ui.clone();
        thread::spawn(move || {
            let _ = serve_client(stream, &key, &host, &ui);
        });
    }
    Ok(())
}

/// Registers on a connection that stays open while this process runs, so the server
/// knows when it ends. Exits once the extension is disabled or uninstalled.
fn hold_registration() {
    let mut held = register_view().ok();
    loop {
        thread::sleep(Duration::from_secs(1));
        let list = held
            .as_mut()
            .and_then(|rpc| rpc_call(rpc, "extension.list", json!({})).ok());
        let Some(list) = list else {
            held = register_view().ok();
            continue;
        };
        let disabled = list["extensions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| {
                row["name"] == "browser" && (row["enabled"] == false || row["installed"] == false)
            });
        if disabled {
            std::process::exit(0);
        }
    }
}

fn register_view() -> Result<BufReader<std::os::unix::net::UnixStream>> {
    let loc = location();
    let secret = fs::read_to_string(loc.state.join("view.secret"))?;
    let mut rpc = desk_core_rpc(&loc)?;
    rpc_call(
        &mut rpc,
        "extension.register",
        json!({"name":"browser","methods":[],"secret": secret.trim()}),
    )?;
    Ok(rpc)
}

fn desk_core_rpc(loc: &desk_core::Location) -> Result<BufReader<std::os::unix::net::UnixStream>> {
    let stream = std::os::unix::net::UnixStream::connect(&loc.control)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut rpc = BufReader::new(stream);
    if let Ok(account) = fs::read_to_string(loc.state.join("account")) {
        let _ = rpc_exchange(&mut rpc, json!({"account": account.trim()}));
    }
    Ok(rpc)
}

fn rpc_exchange(
    rpc: &mut BufReader<std::os::unix::net::UnixStream>,
    request: Value,
) -> Result<Value> {
    writeln!(rpc.get_mut(), "{request}")?;
    let mut line = String::new();
    rpc.read_line(&mut line)?;
    serde_json::from_str(&line).map_err(Error::other)
}

fn rpc_call(
    rpc: &mut BufReader<std::os::unix::net::UnixStream>,
    method: &str,
    params: Value,
) -> Result<Value> {
    let reply = rpc_exchange(
        rpc,
        json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}),
    )?;
    Ok(reply["result"].clone())
}

fn serve_client(mut stream: TcpStream, key: &str, host: &str, ui: &Path) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    // Anyone who can reach the port gets this far, so the request head is bounded.
    let mut reader = BufReader::new(stream.try_clone()?.take(64 * 1024));
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let mut parts = request.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");
    let header_host = headers.get("host").map(String::as_str).unwrap_or("");
    if path == "/terminal" {
        let origin = headers.get("origin").map(String::as_str).unwrap_or("");
        let proto = headers
            .get("sec-websocket-protocol")
            .map(String::as_str)
            .unwrap_or("");
        let upgrade = headers
            .get("upgrade")
            .map(|value| value.eq_ignore_ascii_case("websocket"))
            .unwrap_or(false);
        if !upgrade || header_host != host || origin != format!("http://{host}") || proto != key {
            let _ = stream.shutdown(std::net::Shutdown::Both);
            return Ok(());
        }
        let accept = sha1::base64(&sha1::sha1(
            format!(
                "{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11",
                headers
                    .get("sec-websocket-key")
                    .cloned()
                    .unwrap_or_default()
            )
            .as_bytes(),
        ));
        write!(
            stream,
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\nSec-WebSocket-Protocol: {key}\r\n\r\n"
        )?;
        stream.set_read_timeout(None)?;
        return websocket_session(stream);
    }
    if method != "GET" || header_host != host {
        return http_status(&mut stream, 404, "text/plain", b"");
    }
    let rel = if path == "/" { "/index.html" } else { path };
    let asset = rel.starts_with("/assets/")
        && rel
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/.-_".contains(c));
    if !asset && rel != "/index.html" {
        return http_status(&mut stream, 404, "text/plain", b"");
    }
    let file = ui.join(rel.trim_start_matches('/'));
    match fs::read(&file) {
        Ok(data) => {
            let kind = if rel.ends_with(".js") {
                "text/javascript"
            } else if rel.ends_with(".css") {
                "text/css"
            } else if rel.ends_with(".ttf") {
                "font/ttf"
            } else {
                "text/html"
            };
            http_status(&mut stream, 200, kind, &data)
        }
        Err(_) => http_status(&mut stream, 404, "text/plain", b""),
    }
}

fn http_status(stream: &mut TcpStream, status: u16, kind: &str, body: &[u8]) -> Result<()> {
    let reason = if status == 200 { "OK" } else { "Not Found" };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    Ok(())
}

fn websocket_session(stream: TcpStream) -> Result<()> {
    let write = Arc::new(Mutex::new(stream.try_clone()?));
    let emit = {
        let write = Arc::clone(&write);
        move |message: Value| -> Result<()> {
            ws_send(&mut write.lock().unwrap(), &message.to_string())
        }
    };
    let mut tiles = Tiles::new();
    open(&mut tiles, None, &emit)?;
    let mut notes = desk_core::Notifications::open(&location())?;
    {
        let emit = emit.clone();
        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(500));
            let Ok(list) = notes.poll() else { break };
            for note in list {
                if emit(json!({"notification": note})).is_err() {
                    return;
                }
            }
        });
    }
    let mut reader = BufReader::new(stream);
    loop {
        let Some(text) = ws_read(&mut reader)? else {
            break;
        };
        let request: Value = serde_json::from_str(&text)?;
        // An install can take a minute, and typing on this page must not wait for it.
        let slow = match request["method"].as_str() {
            Some("extension") => {
                let session = tiles.values().next();
                let change =
                    session
                        .ok_or_else(|| Error::other("no session"))
                        .and_then(|session| {
                            session.extension(
                                request["action"].as_str().unwrap_or(""),
                                request["name"].as_str().unwrap_or(""),
                            )
                        });
                Some(Box::new(move || change?().map(|()| Value::Null))
                    as Box<dyn FnOnce() -> Result<Value> + Send>)
            }
            Some("github") => {
                let session = tiles.values().next();
                let action =
                    session
                        .ok_or_else(|| Error::other("no session"))
                        .and_then(|session| {
                            session.github(
                                request["action"].as_str().unwrap_or(""),
                                request["params"].clone(),
                            )
                        });
                Some(Box::new(move || action?()) as _)
            }
            Some("telegram") => {
                let session = tiles.values().next();
                let action =
                    session
                        .ok_or_else(|| Error::other("no session"))
                        .and_then(|session| {
                            session.telegram(
                                request["action"].as_str().unwrap_or(""),
                                request["params"].clone(),
                            )
                        });
                Some(Box::new(move || action?()) as _)
            }
            Some("slack") => {
                let session = tiles.values().next();
                let action =
                    session
                        .ok_or_else(|| Error::other("no session"))
                        .and_then(|session| {
                            session.slack(
                                request["action"].as_str().unwrap_or(""),
                                request["params"].clone(),
                            )
                        });
                Some(Box::new(move || action?()) as _)
            }
            Some("openExtension") => {
                let name = request["name"].as_str().unwrap_or("").to_owned();
                Some(Box::new(move || {
                    desk_core::open_extension(&location(), &name).map(Value::String)
                }) as _)
            }
            _ => None,
        };
        if let Some(slow) = slow {
            let emit = emit.clone();
            thread::spawn(move || {
                let id = request["completion"].clone();
                let _ = emit(match slow() {
                    Ok(result) => json!({"completion": id, "result": result}),
                    Err(error) => json!({"completion": id, "error": error.to_string()}),
                });
            });
            continue;
        }
        if request["method"] == "complete"
            || request["method"] == "chatAction"
            || request["method"] == "cancel"
        {
            let emit = emit.clone();
            thread::spawn(move || {
                let id = request["completion"].clone();
                let result = if request["method"] == "complete" {
                    Session::complete(request["chat"].clone()).map(Value::String)
                } else if request["method"] == "cancel" {
                    Session::cancel(request["id"].as_str().unwrap_or("")).map(|_| Value::Null)
                } else {
                    serde_json::from_value(request["action"].clone())
                        .map_err(Error::other)
                        .and_then(desk_core::chat_action)
                };
                let response = match result {
                    Ok(reply) => json!({"completion": id, "result": reply}),
                    Err(_) => json!({"completion": id, "error": "Provider request failed"}),
                };
                let _ = emit(response);
            });
            continue;
        }
        let req = serde_json::from_value(request)?;
        let response = match run(&mut tiles, req, &emit) {
            Ok(result) => json!({"result": result}),
            Err(error) => json!({"error": error.to_string()}),
        };
        emit(response)?;
    }
    Ok(())
}

fn open(
    tiles: &mut Tiles,
    target: Option<&str>,
    emit: &(impl Fn(Value) -> Result<()> + Clone + Send + 'static),
) -> Result<()> {
    let session = Session::attach(&location())?;
    let pane = if let Some(id) = target {
        session.show(id)?;
        id.to_owned()
    } else {
        session.shown()?
    };
    let updates = session.updates();
    tiles.insert(pane.clone(), session);
    let emit = emit.clone();
    thread::spawn(move || {
        for mut update in updates {
            if update.shown.as_ref().is_some_and(|id| id != &pane)
                || update.screen.as_ref().is_some_and(|s| s.pane != pane)
                || update.screen_rows.as_ref().is_some_and(|s| s.pane != pane)
            {
                let Some(tree) = update.tree.take() else {
                    continue;
                };
                update = desk_core::Update {
                    tree: Some(tree),
                    ..Default::default()
                };
            }
            let mut value = json!(update);
            value["pane"] = json!(pane);
            if emit(json!({"update": value})).is_err() {
                break;
            }
        }
    });
    Ok(())
}

fn run(
    tiles: &mut Tiles,
    Request { pane, command }: Request,
    emit: &(impl Fn(Value) -> Result<()> + Clone + Send + 'static),
) -> Result<Value> {
    use CommandKind::*;
    match command {
        Rename { kind, id, title } => {
            tiles
                .values()
                .next()
                .ok_or_else(|| Error::other("no session"))?
                .rename(&kind, &id, &title)?;
            return Ok(Value::Null);
        }
        Borders { save } => return Ok(json!(location().borders(save)?)),
        Guards { save } => {
            return tiles
                .values()
                .next()
                .ok_or_else(|| Error::other("no session"))?
                .guards(save)
        }
        Look { save } => {
            return tiles
                .values()
                .next()
                .ok_or_else(|| Error::other("no session"))?
                .look(save)
        }
        Extensions => {
            return tiles
                .values()
                .next()
                .ok_or_else(|| Error::other("no session"))?
                .extensions()
        }
        ExtensionEvents { since } => {
            return tiles
                .values()
                .next()
                .ok_or_else(|| Error::other("no session"))?
                .extension_events(since);
        }
        CloseTile => {
            tiles.remove(&pane);
            return Ok(Value::Null);
        }
        CreateTab => {
            let id = tiles
                .values()
                .next()
                .ok_or_else(|| Error::other("no session"))?
                .create_tab()?;
            open(tiles, Some(&id), emit)?;
            return Ok(json!(id));
        }
        Focus | OpenTile if !tiles.contains_key(&pane) => open(tiles, Some(&pane), emit)?,
        _ => {}
    }
    let session = tiles
        .get(&pane)
        .ok_or_else(|| Error::other("tile closed"))?;
    match command {
        OpenTile => (),
        Focus => session.focus()?,
        Scroll { rows, delta } => return session.scroll(rows, delta),
        Wheel { row, col, lines } => session.wheel(row, col, lines)?,
        Mouse { event } => session.mouse(&event)?,
        SendKeys { keys } => session.send_keys(&keys)?,
        Paste { text } => session.paste(&text)?,
        Answer { id, choice } => session.answer(&id, &choice)?,
        Resize { rows, cols } => session.resize(rows, cols)?,
        Split {
            direction,
            ssh,
            branch,
            base,
        } => {
            return session
                .split(
                    &pane,
                    &direction,
                    ssh.as_deref(),
                    branch.as_deref(),
                    base.as_deref(),
                )
                .map(Value::String)
        }
        ClosePane => session.close_pane(&pane)?,
        Zoom => session.zoom(&pane)?,
        PaneReply => return session.pane_reply(&pane).map(Value::String),
        PaneRemote { to } => session.pane_remote(&pane, to.as_deref())?,
        SearchBlocks { query } => return Ok(json!(session.search_pane(&pane, &query)?)),
        CloseTile
        | CreateTab
        | Rename { .. }
        | Borders { .. }
        | Guards { .. }
        | Look { .. }
        | Extensions
        | ExtensionEvents { .. } => unreachable!(),
    }
    Ok(Value::Null)
}

fn ws_send(stream: &mut TcpStream, text: &str) -> Result<()> {
    let payload = text.as_bytes();
    let mut frame = vec![0x81];
    if payload.len() < 126 {
        frame.push(payload.len() as u8);
    } else if payload.len() < 65536 {
        frame.push(126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        frame.push(127);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    stream.write_all(&frame)
}

fn ws_read(reader: &mut BufReader<TcpStream>) -> Result<Option<String>> {
    let mut header = [0u8; 2];
    if reader.read_exact(&mut header).is_err() {
        return Ok(None);
    }
    let opcode = header[0] & 0x0f;
    let masked = header[1] & 0x80 != 0;
    let mut len = (header[1] & 0x7f) as usize;
    if len == 126 {
        let mut ext = [0u8; 2];
        reader.read_exact(&mut ext)?;
        len = u16::from_be_bytes(ext) as usize;
    } else if len == 127 {
        let mut ext = [0u8; 8];
        reader.read_exact(&mut ext)?;
        len = u64::from_be_bytes(ext) as usize;
    }
    if len > 1024 * 1024 {
        return Ok(None);
    }
    let mut mask = [0u8; 4];
    if masked {
        reader.read_exact(&mut mask)?;
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    if masked {
        for (i, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask[i % 4];
        }
    }
    if opcode == 8 {
        return Ok(None);
    }
    if opcode != 1 {
        return Ok(Some(String::new()));
    }
    if payload.contains(&b'\n') {
        return Ok(None);
    }
    String::from_utf8(payload).map(Some).map_err(Error::other)
}
