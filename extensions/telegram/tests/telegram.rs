//! M65: the Telegram extension against a fake Bot API and a fake agent.

#[path = "../../../crates/ptyra/tests/support/temp.rs"]
mod temp;

use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const TOKEN: &str = "123456:TEST-TOKEN-not-real";
const TOKEN2: &str = "654321:OTHER-TOKEN-not-real";
const BAD: &str = "000000:BAD-TOKEN-not-real";
const USER: i64 = 4242;

struct Bot {
    url: String,
    state: Arc<Mutex<BotState>>,
}

struct BotState {
    updates: Vec<Value>,
    sent: Vec<Value>,
    next_message: i64,
    calls: Vec<String>,
    hang_updates: bool,
    conflict: bool,
    send_429: u32,
    last_offset: Option<i64>,
    answered: Vec<String>,
    edited: Vec<i64>,
}

impl Bot {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(BotState {
            updates: Vec::new(),
            sent: Vec::new(),
            next_message: 1,
            calls: Vec::new(),
            hang_updates: false,
            conflict: false,
            send_429: 0,
            last_offset: None,
            answered: Vec::new(),
            edited: Vec::new(),
        }));
        let shared = state.clone();
        thread::spawn(move || loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    let shared = shared.clone();
                    thread::spawn(move || handle(stream, shared));
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
            }
        });
        Self { url, state }
    }

    fn push(&self, update: Value) {
        self.state.lock().unwrap().updates.push(update);
    }

    fn sent(&self) -> Vec<Value> {
        self.state.lock().unwrap().sent.clone()
    }

    fn texts(&self) -> Vec<String> {
        self.sent()
            .iter()
            .filter_map(|row| row["text"].as_str().map(str::to_string))
            .collect()
    }

    fn calls(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.clone()
    }

    fn hang_updates(&self, hang: bool) {
        self.state.lock().unwrap().hang_updates = hang;
    }

    fn conflict(&self, on: bool) {
        self.state.lock().unwrap().conflict = on;
    }

    fn fail_sends(&self, n: u32) {
        self.state.lock().unwrap().send_429 = n;
    }

    fn answered(&self) -> Vec<String> {
        self.state.lock().unwrap().answered.clone()
    }

    fn edited(&self) -> Vec<i64> {
        self.state.lock().unwrap().edited.clone()
    }
}

fn handle(mut stream: TcpStream, state: Arc<Mutex<BotState>>) {
    // On macOS an accepted stream inherits the listener's non-blocking mode.
    stream.set_nonblocking(false).unwrap();
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => return,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(_) => return,
        }
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let header_end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let header = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut length = 0usize;
    for line in header.lines() {
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    while buf.len() < header_end + length {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(_) => break,
        }
    }
    let body = String::from_utf8_lossy(&buf[header_end..header_end + length]).into_owned();
    let path = header
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/");
    let reply = route(path, &body, &state);
    let bytes = reply.to_string();
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{bytes}",
        bytes.len()
    );
}

fn route(path: &str, body: &str, state: &Arc<Mutex<BotState>>) -> Value {
    let method = path.rsplit('/').next().unwrap_or("");
    let token = path
        .split('/')
        .find_map(|part| part.strip_prefix("bot"))
        .unwrap_or("");
    let params: Value = if body.is_empty() {
        query(path)
    } else {
        serde_json::from_str(body).unwrap_or_else(|_| query(path))
    };
    {
        let mut bot = state.lock().unwrap();
        bot.calls.push(method.to_string());
    }
    match method {
        "getMe" => {
            while state.lock().unwrap().hang_updates {
                thread::sleep(Duration::from_millis(50));
            }
            if token == BAD {
                json!({"ok": false, "error_code": 401, "description": "Unauthorized"})
            } else if token == TOKEN2 {
                json!({"ok": true, "result": {"id": 2, "is_bot": true, "username": "other_bot"}})
            } else {
                json!({"ok": true, "result": {"id": 1, "is_bot": true, "username": "ptyra_bot"}})
            }
        }
        "getUpdates" => {
            let offset = params["offset"].as_i64().unwrap_or(0);
            let timeout = params["timeout"].as_u64().unwrap_or(0);
            {
                let mut bot = state.lock().unwrap();
                bot.last_offset = Some(offset);
                if bot.conflict {
                    return json!({"ok": false, "error_code": 409, "description": "Conflict: terminated by other getUpdates"});
                }
            }
            let start = Instant::now();
            loop {
                {
                    let mut bot = state.lock().unwrap();
                    if bot.hang_updates {
                        drop(bot);
                        thread::sleep(Duration::from_millis(50));
                        if start.elapsed() >= Duration::from_secs(20) {
                            return json!({"ok": true, "result": []});
                        }
                        continue;
                    }
                    if offset < 0 {
                        let newest = bot
                            .updates
                            .iter()
                            .filter_map(|update| update["update_id"].as_i64())
                            .max();
                        let result = newest
                            .and_then(|id| {
                                bot.updates
                                    .iter()
                                    .find(|update| update["update_id"].as_i64() == Some(id))
                                    .cloned()
                            })
                            .into_iter()
                            .collect::<Vec<_>>();
                        return json!({"ok": true, "result": result});
                    }
                    bot.updates
                        .retain(|update| update["update_id"].as_i64().unwrap_or(0) >= offset);
                    if !bot.updates.is_empty() {
                        return json!({"ok": true, "result": bot.updates.clone()});
                    }
                }
                if start.elapsed() >= Duration::from_secs(timeout.min(2)) {
                    return json!({"ok": true, "result": []});
                }
                thread::sleep(Duration::from_millis(30));
            }
        }
        "sendMessage" => {
            let mut bot = state.lock().unwrap();
            if bot.send_429 > 0 {
                bot.send_429 -= 1;
                return json!({"ok": false, "error_code": 429, "description": "Too Many Requests", "parameters": {"retry_after": 1}});
            }
            let id = bot.next_message;
            bot.next_message += 1;
            let mut row = params.clone();
            row["message_id"] = json!(id);
            bot.sent.push(row);
            json!({"ok": true, "result": {"message_id": id, "chat": {"id": USER, "type": "private"}, "text": params["text"]}})
        }
        "answerCallbackQuery" => {
            if let Some(id) = params["callback_query_id"].as_str() {
                state.lock().unwrap().answered.push(id.to_string());
            }
            json!({"ok": true, "result": true})
        }
        "editMessageReplyMarkup" | "editMessageText" => {
            if let Some(id) = params["message_id"].as_i64() {
                state.lock().unwrap().edited.push(id);
            }
            json!({"ok": true, "result": true})
        }
        _ => json!({"ok": false, "description": method}),
    }
}

fn query(path: &str) -> Value {
    let mut map = serde_json::Map::new();
    if let Some((_, q)) = path.split_once('?') {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if let Ok(n) = v.parse::<i64>() {
                    map.insert(k.into(), json!(n));
                } else {
                    map.insert(k.into(), json!(v));
                }
            }
        }
    }
    Value::Object(map)
}

struct Server {
    child: Child,
    dir: PathBuf,
    home: PathBuf,
    state: PathBuf,
    socket: String,
}

impl Server {
    fn start(bot: &Bot, store: &Path) -> Self {
        let dir = temp::dir();
        let home = dir.join("home");
        let state = dir.join("state");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&state).unwrap();
        fs::write(home.join(".zshrc"), "").unwrap();
        let socket = dir.join("test.sock").display().to_string();
        let child = spawn(&home, &state, &socket, bot, store);
        wait_until(|| Path::new(&socket).exists(), "socket");
        Self {
            child,
            dir,
            home,
            state,
            socket,
        }
    }

    fn restart(&mut self, bot: &Bot, store: &Path) {
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        let _ = self.child.wait();
        wait_until(|| !Path::new(&self.socket).exists(), "socket gone");
        self.child = spawn(&self.home, &self.state, &self.socket, bot, store);
        wait_until(|| Path::new(&self.socket).exists(), "socket back");
    }

    fn attach(&self) -> (String, String) {
        let secret = fs::read_to_string(self.state.join("view.secret")).unwrap();
        let reply: Value = serde_json::from_str(&rpc(
            &self.socket,
            "view.attach",
            &json!({"secret": secret.trim()}).to_string(),
        ))
        .unwrap();
        (
            reply["result"]["id"].as_str().unwrap().into(),
            reply["result"]["token"].as_str().unwrap().into(),
        )
    }

    fn view(&self, method: &str, mut params: Value) -> Value {
        let attached = self.attach();
        params["client"] = json!(attached.0);
        params["token"] = json!(attached.1);
        serde_json::from_str(&rpc(&self.socket, method, &params.to_string())).unwrap()
    }

    fn pane(&self) -> String {
        let listed: Value = serde_json::from_str(&rpc(&self.socket, "pane.list", "{}")).unwrap();
        listed["result"][0]["id"].as_str().unwrap().into()
    }

    fn install(&self) {
        let from = self.dir.join("package-telegram");
        fs::create_dir_all(&from).unwrap();
        let mut manifest: Value = serde_json::from_str(include_str!("../extension.json")).unwrap();
        manifest.as_object_mut().unwrap().remove("build");
        fs::copy(env!("CARGO_BIN_EXE_telegram"), from.join("telegram")).unwrap();
        fs::write(from.join("extension.json"), manifest.to_string()).unwrap();
        let installed = self.view(
            "extension.install",
            json!({"name": "telegram", "from": from}),
        );
        assert!(installed.get("error").is_none(), "{installed}");
        wait_until(|| telegram_started(&self.socket), "telegram running");
    }

    fn token(&self, _pane: &str) -> String {
        fs::read_to_string(self.dir.join("report-token"))
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    fn data_dir(&self) -> PathBuf {
        if cfg!(target_os = "macos") {
            self.home.join("Library/Application Support/ptyra")
        } else {
            self.home.join(".local/state/ptyra")
        }
    }

    fn telegram_json(&self) -> PathBuf {
        self.data_dir().join("telegram.json")
    }

    fn turn_on(&self, pane: &str) {
        let attached = self.attach();
        let on: Value = serde_json::from_str(&rpc(
            &self.socket,
            "pane.remote",
            &json!({"pane": pane, "to": "telegram", "client": attached.0, "token": attached.1})
                .to_string(),
        ))
        .unwrap();
        assert!(on.get("error").is_none(), "{on}");
    }

    fn turn_off(&self, pane: &str) {
        let attached = self.attach();
        let off: Value = serde_json::from_str(&rpc(
            &self.socket,
            "pane.remote",
            &json!({"pane": pane, "to": null, "client": attached.0, "token": attached.1})
                .to_string(),
        ))
        .unwrap();
        assert!(off.get("error").is_none(), "{off}");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        let _ = self.child.wait();
    }
}

fn spawn(home: &Path, state: &Path, socket: &str, bot: &Bot, store: &Path) -> Child {
    Command::new(ptyra_bin())
        .arg("serve")
        .env_clear()
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into()),
        )
        .env("HOME", home)
        .env("SHELL", "/bin/bash")
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", home)
        .env("PTYRA_SOCKET", socket)
        .env("PTYRA_STATE", state)
        .env("TMPDIR", home)
        .env("PTYRA_TELEGRAM_API", &bot.url)
        .env("PTYRA_TELEGRAM_STORE", store)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve")
}

fn ptyra_bin() -> PathBuf {
    std::env::var_os("PTYRA_TEST_SERVER")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/ptyra")
        })
}

fn telegram_started(socket: &str) -> bool {
    // Catalog 0.1.0 lists a 0.2.0 install as "update available" even after it registers.
    // The manifest's methods are listed before the process claims them.
    let listed: Value =
        serde_json::from_str(&rpc(socket, "extension.list", "{}")).unwrap_or(Value::Null);
    listed["result"]["extensions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|ext| {
            ext["name"] == "telegram"
                && ext["claimed"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|method| method == "telegram.status")
        })
}

fn rpc(socket: &str, method: &str, params: &str) -> String {
    let stream = UnixStream::connect(socket).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let mut writer = stream.try_clone().unwrap();
    writeln!(
        writer,
        r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{params}}}"#
    )
    .unwrap();
    let mut line = String::new();
    let _ = BufReader::new(stream).read_line(&mut line);
    line
}

// Long, because macOS checks each freshly copied program before its first run, which takes
// a while on a busy machine.
fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(90) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("{message}");
}

fn start_agent(server: &Server, pane: &str, capture: &Path) {
    start_agent_state(server, pane, capture, "idle");
}

fn start_agent_state(server: &Server, pane: &str, capture: &Path, state: &str) {
    let script = server.dir.join(format!("agent-{pane}.py"));
    fs::write(
        &script,
        format!(
            r#"#!/usr/bin/env python3
import os, sys, time, tty as ttylib, termios
token = os.environ["PTYRA_REPORT"]
open({:?}, "w").write(token)
tty = open(os.environ.get("PTYRA_TTY", "/dev/tty"), "w")
def report(state):
    tty.write("\033]7701;%s;claude;%s\007" % (token, state))
    tty.flush()
report({state:?})
print("AGENT-READY", flush=True)
fd = sys.stdin.fileno()
old = termios.tcgetattr(fd)
ttylib.setraw(fd)
out = open({:?}, "ab")
buf = b""
while True:
    b = os.read(fd, 1)
    if not b:
        break
    buf += b
    out.write(b)
    out.flush()
    if b"\x1b[201~" in buf and b"\r" in buf:
        text = buf.decode("utf-8", "replace")
        for marker in ("\x1b[200~", "\x1b[201~"):
            text = text.replace(marker, "")
        text = text.replace("\r", "").strip()
        report("working")
        print("GOT:" + text, flush=True)
        time.sleep(0.2)
        report("done")
        buf = b""
"#,
            server.dir.join("report-token").display().to_string(),
            capture.display().to_string()
        ),
    )
    .unwrap();
    let mut perms = fs::metadata(&script).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&script, perms).unwrap();
    wait_until(
        || {
            rpc(
                &server.socket,
                "pane.wait_for",
                &format!(r#"{{"pane":"{pane}","until":"prompt","timeout":2000}}"#),
            )
            .contains("\"ready\":true")
        },
        "prompt",
    );
    let params =
        json!({"pane": pane, "command": format!("python3 {}", script.display()), "wait": false});
    wait_until(
        || rpc(&server.socket, "block.run", &params.to_string()).contains("\"result\""),
        "start agent",
    );
    wait_until(
        || {
            rpc(
                &server.socket,
                "pane.read",
                &format!(r#"{{"pane":"{pane}","target":"live"}}"#),
            )
            .contains("AGENT-READY")
        },
        "agent ready",
    );
    let _ = rpc(
        &server.socket,
        "input.release",
        &format!(r#"{{"pane":"{pane}"}}"#),
    );
}

fn private_text(update_id: i64, message_id: i64, text: &str) -> Value {
    json!({
        "update_id": update_id,
        "message": {
            "message_id": message_id,
            "date": now_secs(),
            "from": {"id": USER, "is_bot": false, "first_name": "Pat", "username": "pat"},
            "chat": {"id": USER, "type": "private"},
            "text": text
        }
    })
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn setup() -> (Bot, PathBuf, Server) {
    let bot = Bot::start();
    let store = temp::dir().join("telegram-token");
    let server = Server::start(&bot, &store);
    wait_until(
        || rpc(&server.socket, "pane.list", "{}").contains("\"id\""),
        "pane",
    );
    server.install();
    (bot, store, server)
}

fn connect_pair(bot: &Bot, server: &Server, token: &str) -> String {
    let connected = server.view("telegram.connect", json!({"bot_token": token}));
    assert!(connected.get("error").is_none(), "{connected}");
    let code = connected["result"]["code"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(!code.is_empty(), "{connected}");
    bot.push(private_text(1, 10, &code));
    wait_until(
        || bot.texts().iter().any(|text| text.contains("Paired")),
        "paired reply",
    );
    code
}

fn children_of(pid: u32) -> Vec<u32> {
    let out = Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .filter_map(|part| part.parse().ok())
        .collect()
}

fn alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[test]
fn process_exits_when_the_server_fd_closes() {
    let dir = temp::dir();
    let home = dir.join("home");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join(".zshrc"), "").unwrap();
    let (ours, theirs) = UnixStream::pair().unwrap();
    let fd = theirs.as_raw_fd();
    let mut command = Command::new(env!("CARGO_BIN_EXE_telegram"));
    command
        .env_clear()
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into()),
        )
        .env("HOME", &home)
        .env("PTYRA_EXTENSION_FD", "3")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        command.pre_exec(move || {
            if libc::dup2(fd, 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn().expect("telegram");
    drop(theirs);
    thread::sleep(Duration::from_millis(200));
    drop(ours);
    let start = Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            return;
        }
        if start.elapsed() > Duration::from_secs(90) {
            let _ = child.kill();
            panic!("telegram stayed up after fd 3 closed");
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn server_stop_does_not_leave_an_orphan_poller() {
    let (bot, store, server) = setup();
    let _ = store;
    let kids = children_of(server.child.id());
    assert!(!kids.is_empty(), "telegram child missing");
    unsafe {
        libc::kill(server.child.id() as i32, libc::SIGTERM);
    }
    wait_until(|| kids.iter().all(|pid| !alive(*pid)), "telegram exited");
    let before = bot.calls().len();
    thread::sleep(Duration::from_millis(400));
    assert_eq!(bot.calls().len(), before, "{:?}", bot.calls());
}

#[test]
fn status_returns_while_telegram_hangs() {
    let (bot, store, server) = setup();
    let _ = store;
    let _ = connect_pair(&bot, &server, TOKEN);
    bot.hang_updates(true);
    thread::sleep(Duration::from_millis(300));
    let start = Instant::now();
    let status = server.view("telegram.status", json!({}));
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "status waited {:?}",
        start.elapsed()
    );
    assert_eq!(status["result"]["state"], "connected", "{status}");
}

#[test]
fn no_token_makes_no_telegram_calls_and_json_is_stable() {
    let (bot, store, server) = setup();
    let _ = store;
    thread::sleep(Duration::from_millis(600));
    assert!(
        bot.calls()
            .iter()
            .all(|method| method != "getUpdates" && method != "getMe"),
        "{:?}",
        bot.calls()
    );
    let _ = connect_pair(&bot, &server, TOKEN);
    thread::sleep(Duration::from_millis(600));
    let changed = || {
        fs::metadata(server.telegram_json())
            .unwrap()
            .modified()
            .unwrap()
    };
    let first = changed();
    thread::sleep(Duration::from_millis(1200));
    assert_eq!(first, changed(), "telegram.json rewritten while idle");
}

#[test]
fn offset_save_failure_does_not_act() {
    let (bot, _store, server) = setup();
    let _ = connect_pair(&bot, &server, TOKEN);
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    server.turn_on(&pane);
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let dir = server.data_dir();
    fs::create_dir_all(&dir).unwrap();
    let mut perms = fs::metadata(&dir).unwrap().permissions();
    perms.set_mode(0o555);
    fs::set_permissions(&dir, perms).unwrap();
    bot.push(private_text(2, 11, "IBAI: should not arrive"));
    thread::sleep(Duration::from_millis(1500));
    let got = fs::read(&capture).unwrap_or_default();
    let status = server.view("telegram.status", json!({}));
    let polls = || {
        bot.calls()
            .iter()
            .filter(|call| *call == "getUpdates")
            .count()
    };
    let before = polls();
    thread::sleep(Duration::from_secs(1));
    let polled = polls() - before;
    let mut restore = fs::metadata(&dir).unwrap().permissions();
    restore.set_mode(0o755);
    fs::set_permissions(&dir, restore).unwrap();
    assert!(polled <= 2, "polled {polled} times in a second");
    assert!(
        !String::from_utf8_lossy(&got).contains("should not arrive"),
        "{}",
        String::from_utf8_lossy(&got)
    );
    assert!(
        status["result"]["error"]
            .as_str()
            .is_some_and(|e| !e.is_empty()),
        "{status}"
    );
}

#[test]
fn a_429_send_is_retried_in_order() {
    let (bot, store, server) = setup();
    let _ = store;
    let _ = connect_pair(&bot, &server, TOKEN);
    bot.fail_sends(1);
    bot.push(private_text(2, 11, "/panes"));
    wait_until(
        || {
            bot.texts()
                .iter()
                .any(|text| text.contains("Chat is off in every pane"))
        },
        "panes after 429",
    );
    assert_eq!(bot.state.lock().unwrap().send_429, 0, "the 429 was used");
}

#[test]
fn token_is_kept_in_memory_after_connect() {
    let (bot, store, server) = setup();
    let _ = connect_pair(&bot, &server, TOKEN);
    fs::remove_file(&store).unwrap();
    bot.push(private_text(2, 11, "/help"));
    wait_until(
        || bot.texts().iter().any(|text| text.contains("/panes")),
        "help after store gone",
    );
}

#[test]
fn refused_connect_keeps_the_old_token() {
    let (bot, store, server) = setup();
    let _ = connect_pair(&bot, &server, TOKEN);
    let stored = fs::read_to_string(&store).unwrap();
    assert!(!stored.is_empty(), "token store empty");
    let refused = server.view("telegram.connect", json!({"bot_token": BAD}));
    assert!(refused.get("error").is_some(), "{refused}");
    let kept = fs::read_to_string(&store).unwrap();
    assert_eq!(kept.trim(), stored.trim());
    let status = server.view("telegram.status", json!({}));
    assert_eq!(status["result"]["state"], "connected", "{status}");
    assert_eq!(status["result"]["bot"], "ptyra_bot", "{status}");
}

#[test]
fn connecting_another_bot_starts_after_its_newest_update() {
    let (bot, store, server) = setup();
    let _ = store;
    let _ = connect_pair(&bot, &server, TOKEN);
    bot.push(private_text(50, 20, "/help"));
    wait_until(
        || bot.texts().iter().any(|text| text.contains("/panes")),
        "help on first bot",
    );
    let connected = server.view("telegram.connect", json!({"bot_token": TOKEN2}));
    assert!(connected.get("error").is_none(), "{connected}");
    assert_eq!(connected["result"]["bot"], "other_bot", "{connected}");
    let code = connected["result"]["code"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(!code.is_empty(), "{connected}");
    bot.push(private_text(51, 30, &code));
    wait_until(
        || {
            bot.texts()
                .iter()
                .filter(|text| text.contains("Paired"))
                .count()
                >= 2
        },
        "paired on second bot",
    );
}

#[test]
fn start_before_pairing_is_ignored() {
    let (bot, store, server) = setup();
    let _ = store;
    let connected = server.view("telegram.connect", json!({"bot_token": TOKEN}));
    let code = connected["result"]["code"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(!code.is_empty(), "{connected}");
    for i in 0..5 {
        bot.push(private_text(i + 1, 10 + i, "/start"));
    }
    thread::sleep(Duration::from_millis(800));
    assert!(bot.texts().is_empty(), "{:?}", bot.texts());
    bot.push(private_text(6, 20, &code));
    wait_until(
        || bot.texts().iter().any(|text| text.contains("Paired")),
        "code still works after /start",
    );
}

#[test]
fn five_wrong_codes_set_status_error() {
    let (bot, store, server) = setup();
    let _ = store;
    let connected = server.view("telegram.connect", json!({"bot_token": TOKEN}));
    assert!(connected.get("error").is_none(), "{connected}");
    for i in 0..5 {
        bot.push(private_text(i + 1, 10 + i, &format!("00000{i}")));
    }
    wait_until(
        || {
            let status = server.view("telegram.status", json!({}));
            status["result"]["state"] == "error"
        },
        "pairing error status",
    );
    let status = server.view("telegram.status", json!({}));
    assert_eq!(
        status["result"]["error"], "Too many wrong codes. Connect again for a new one.",
        "{status}"
    );
}

#[test]
fn restart_unpaired_asks_to_connect_again() {
    let (bot, store, mut server) = setup();
    let connected = server.view("telegram.connect", json!({"bot_token": TOKEN}));
    assert!(connected.get("error").is_none(), "{connected}");
    server.restart(&bot, &store);
    wait_until(
        || telegram_started(&server.socket),
        "telegram after restart",
    );
    let status = server.view("telegram.status", json!({}));
    assert_eq!(status["result"]["state"], "error", "{status}");
    assert_eq!(
        status["result"]["error"], "Not paired yet. Connect again for a new code.",
        "{status}"
    );
}

#[test]
fn status_shows_and_clears_a_telegram_error() {
    let (bot, store, server) = setup();
    let _ = store;
    let _ = connect_pair(&bot, &server, TOKEN);
    bot.conflict(true);
    wait_until(
        || {
            let status = server.view("telegram.status", json!({}));
            status["result"]["error"]
                .as_str()
                .is_some_and(|error| error.contains("Conflict") || error.contains("409"))
        },
        "conflict in status",
    );
    let failed = server.view("telegram.status", json!({}));
    assert_eq!(failed["result"]["state"], "connected", "{failed}");
    bot.conflict(false);
    wait_until(
        || {
            let status = server.view("telegram.status", json!({}));
            status["result"].get("error").is_none()
                || status["result"]["error"].as_str() == Some("")
                || status["result"]["error"].is_null()
        },
        "error cleared",
    );
}

#[test]
fn account_is_the_username() {
    let (bot, store, server) = setup();
    let _ = store;
    let _ = connect_pair(&bot, &server, TOKEN);
    let status = server.view("telegram.status", json!({}));
    assert_eq!(status["result"]["account"], "@pat", "{status}");
}

#[test]
fn pair_send_and_reply() {
    let (bot, store, server) = setup();
    let _ = store;
    let pane = server.pane();
    let renamed = server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    assert!(renamed.get("error").is_none(), "{renamed}");
    let off = server.view("telegram.status", json!({}));
    assert_eq!(off["result"]["state"], "off", "{off}");
    let _ = connect_pair(&bot, &server, TOKEN);
    server.turn_on(&pane);
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    bot.push(private_text(2, 11, "IBAI: hello from phone"));
    wait_until(
        || {
            fs::read(&capture)
                .ok()
                .is_some_and(|bytes| String::from_utf8_lossy(&bytes).contains("hello from phone"))
        },
        "agent received the message",
    );
    let got = fs::read(&capture).unwrap();
    assert!(!got.is_empty(), "capture empty");
    wait_until(
        || {
            bot.texts()
                .iter()
                .any(|text| text.contains("Sent to claude in IBAI"))
        },
        "sent confirmation",
    );
    let token = server.token(&pane);
    assert!(!token.is_empty(), "report token missing");
    let reply = rpc(
        &server.socket,
        "agent.event",
        &json!({"token": token, "kind": "reply", "text": "Added 14 tests, all pass."}).to_string(),
    );
    assert!(reply.contains("result"), "{reply}");
    wait_until(
        || {
            bot.texts()
                .iter()
                .any(|text| text.contains("Added 14 tests, all pass."))
        },
        "reply reached telegram",
    );
}

#[test]
fn yes_answers_a_question() {
    let (bot, store, server) = setup();
    let _ = store;
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&bot, &server, TOKEN);
    server.turn_on(&pane);
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let token = server.token(&pane);
    assert!(!token.is_empty(), "report token missing");
    let asked = rpc(
        &server.socket,
        "agent.event",
        &json!({
            "token": token,
            "kind": "question",
            "tool": "Bash",
            "text": "git push origin main"
        })
        .to_string(),
    );
    let qid = serde_json::from_str::<Value>(&asked).unwrap()["result"]["id"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(!qid.is_empty(), "{asked}");
    wait_until(
        || {
            bot.sent().iter().any(|row| {
                row["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("git push origin main"))
                    && row.get("reply_markup").is_some()
            })
        },
        "question with buttons",
    );
    let message_id = bot
        .sent()
        .iter()
        .find(|row| {
            row["text"]
                .as_str()
                .is_some_and(|text| text.contains("git push origin main"))
        })
        .and_then(|row| row["message_id"].as_i64())
        .unwrap();
    bot.push(json!({
        "update_id": 3,
        "callback_query": {
            "id": "cb1",
            "from": {"id": USER, "is_bot": false, "first_name": "Pat", "username": "pat"},
            "data": format!("allow:{qid}"),
            "message": {
                "message_id": message_id,
                "chat": {"id": USER, "type": "private"}
            }
        }
    }));
    wait_until(
        || {
            rpc(
                &server.socket,
                "agent.decision",
                &json!({"token": token, "id": qid}).to_string(),
            )
            .contains(r#""decision":"allow""#)
        },
        "yes decided",
    );
    wait_until(|| bot.edited().contains(&message_id), "buttons removed");
}

#[test]
fn a_repeated_update_is_typed_once() {
    let (bot, store, server) = setup();
    let _ = store;
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&bot, &server, TOKEN);
    server.turn_on(&pane);
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    bot.push(private_text(2, 11, "IBAI: hello from phone"));
    wait_until(
        || {
            fs::read(&capture)
                .ok()
                .is_some_and(|bytes| String::from_utf8_lossy(&bytes).contains("hello from phone"))
        },
        "agent received the message",
    );
    bot.push(private_text(2, 11, "IBAI: hello from phone"));
    thread::sleep(Duration::from_millis(800));
    let again = fs::read(&capture).unwrap();
    assert!(!again.is_empty(), "capture empty after repeat");
    assert_eq!(
        String::from_utf8_lossy(&again)
            .matches("hello from phone")
            .count(),
        1,
        "{}",
        String::from_utf8_lossy(&again)
    );
}

#[test]
fn restart_keeps_pairing_and_forget_clears_it() {
    let (bot, store, mut server) = setup();
    let _ = connect_pair(&bot, &server, TOKEN);
    server.restart(&bot, &store);
    wait_until(
        || telegram_started(&server.socket),
        "telegram after restart",
    );
    let kept = server.view("telegram.status", json!({}));
    assert_eq!(kept["result"]["state"], "connected", "{kept}");
    let forgotten = server.view("telegram.forget", json!({}));
    assert!(forgotten.get("error").is_none(), "{forgotten}");
    let after = server.view("telegram.status", json!({}));
    assert_eq!(after["result"]["state"], "off", "{after}");
}

#[test]
fn held_message_drop_is_announced_after_restart() {
    let (bot, store, mut server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&bot, &server, TOKEN);
    server.turn_on(&pane);
    let capture = server.dir.join("capture");
    start_agent_state(&server, &pane, &capture, "working");
    bot.push(private_text(2, 11, "IBAI: hold this"));
    wait_until(
        || bot.texts().iter().any(|text| text.contains("Held")),
        "held note",
    );
    server.restart(&bot, &store);
    wait_until(
        || telegram_started(&server.socket),
        "telegram after restart",
    );
    wait_until(
        || {
            bot.texts().iter().any(|text| {
                text.contains("ptyra restarted, so the message held for IBAI was dropped.")
            })
        },
        "restart drop note",
    );
}

#[test]
fn turning_chat_off_drops_a_held_message() {
    let (bot, store, server) = setup();
    let _ = store;
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&bot, &server, TOKEN);
    server.turn_on(&pane);
    let capture = server.dir.join("capture");
    start_agent_state(&server, &pane, &capture, "working");
    bot.push(private_text(2, 11, "IBAI: hold this"));
    wait_until(
        || bot.texts().iter().any(|text| text.contains("Held")),
        "held note",
    );
    server.turn_off(&pane);
    wait_until(
        || {
            bot.texts()
                .iter()
                .any(|text| text.to_lowercase().contains("drop"))
        },
        "drop note after chat off",
    );
    server.turn_on(&pane);
    thread::sleep(Duration::from_millis(800));
    let got = fs::read(&capture).unwrap_or_default();
    assert!(
        !String::from_utf8_lossy(&got).contains("hold this"),
        "{}",
        String::from_utf8_lossy(&got)
    );
}

/// Telegram is slow to take a reply, and the person turns chat off meanwhile.
#[test]
fn turning_chat_off_drops_a_reply_still_waiting_to_send() {
    let (bot, _store, server) = setup();
    let pane = server.pane();
    let _ = connect_pair(&bot, &server, TOKEN);
    server.turn_on(&pane);
    start_agent(&server, &pane, &server.dir.join("capture"));
    let token = server.token(&pane);
    wait_until(
        || bot.texts().iter().any(|text| text.contains("Paired")),
        "paired note",
    );
    thread::sleep(Duration::from_millis(700));
    let sends = || {
        let calls = bot.calls();
        calls.iter().filter(|call| *call == "sendMessage").count()
    };
    let before = sends();
    bot.fail_sends(4);
    let reply = json!({"token": token, "kind": "reply", "text": "waiting-reply"});
    rpc(&server.socket, "agent.event", &reply.to_string());
    wait_until(|| sends() > before, "first try");
    server.turn_off(&pane);
    thread::sleep(Duration::from_millis(2500));
    bot.fail_sends(0);
    bot.push(private_text(2, 11, "/panes"));
    wait_until(
        || bot.texts().iter().any(|text| text.contains("Chat is off")),
        "later messages still go out",
    );
    let texts = bot.texts();
    assert!(
        !texts.iter().any(|text| text.contains("waiting-reply")),
        "{texts:?}"
    );
}

/// Forget says so when it could not save, and a second try finishes it.
#[test]
fn a_forget_that_cannot_save_is_an_error() {
    let (bot, store, server) = setup();
    let _ = connect_pair(&bot, &server, TOKEN);
    let writable = |mode: u32| {
        let dir = server.data_dir();
        fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    };
    writable(0o555);
    let failed = server.view("telegram.forget", json!({}));
    let status = server.view("telegram.status", json!({}));
    let other = server.view("telegram.connect", json!({"bot_token": TOKEN2}));
    let kept = fs::read_to_string(&store).unwrap_or_default();
    writable(0o755);
    assert!(failed.get("error").is_some(), "{failed}");
    assert_eq!(status["result"]["state"], "error", "{status}");
    // The file still names the old account, so no new token may be saved beside it.
    assert!(other.get("error").is_some(), "{other}");
    assert!(!kept.contains(TOKEN2), "{kept}");

    let done = server.view("telegram.forget", json!({}));
    assert!(done.get("error").is_none(), "{done}");
    let after = server.view("telegram.status", json!({}));
    assert_eq!(after["result"]["state"], "off", "{after}");
    let saved = fs::read_to_string(server.telegram_json()).unwrap();
    assert!(!saved.contains("paired"), "{saved}");
}

#[test]
fn a_stranger_tap_is_not_answered() {
    let (bot, store, server) = setup();
    let _ = store;
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&bot, &server, TOKEN);
    server.turn_on(&pane);
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let token = server.token(&pane);
    let asked = rpc(
        &server.socket,
        "agent.event",
        &json!({
            "token": token,
            "kind": "question",
            "tool": "Bash",
            "text": "git push origin main"
        })
        .to_string(),
    );
    let qid = serde_json::from_str::<Value>(&asked).unwrap()["result"]["id"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(!qid.is_empty(), "{asked}");
    wait_until(
        || {
            bot.sent().iter().any(|row| {
                row["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("git push origin main"))
            })
        },
        "question",
    );
    bot.push(json!({
        "update_id": 3,
        "callback_query": {
            "id": "cb-stranger",
            "from": {"id": 99, "is_bot": false, "first_name": "Eve"},
            "data": format!("allow:{qid}"),
            "message": {
                "message_id": 99,
                "chat": {"id": 99, "type": "private"}
            }
        }
    }));
    thread::sleep(Duration::from_millis(800));
    assert!(
        !bot.answered().iter().any(|id| id == "cb-stranger"),
        "{:?}",
        bot.answered()
    );
}

#[test]
fn connect_skips_updates_from_before_the_code() {
    let (bot, store, server) = setup();
    let _ = store;
    bot.push(private_text(1, 10, "before the code"));
    let connected = server.view("telegram.connect", json!({"bot_token": TOKEN}));
    let code = connected["result"]["code"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(!code.is_empty(), "{connected}");
    thread::sleep(Duration::from_millis(600));
    assert!(bot.texts().is_empty(), "{:?}", bot.texts());
    bot.push(private_text(2, 11, &code));
    wait_until(
        || bot.texts().iter().any(|text| text.contains("Paired")),
        "paired after skip",
    );
}

/// Chat waiting to go out belongs to the old pairing, and so do replies from the time between.
#[test]
fn a_new_pairing_gets_nothing_from_before_it() {
    let (bot, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&bot, &server, TOKEN);
    server.turn_on(&pane);
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let reply = |text: &str| {
        let sent = rpc(
            &server.socket,
            "agent.event",
            &json!({"token": server.token(&pane), "kind": "reply", "text": text}).to_string(),
        );
        assert!(sent.contains(r#""id":""#), "{sent}");
    };
    bot.fail_sends(3);
    reply("waiting when forgotten");
    thread::sleep(Duration::from_millis(800));
    server.view("telegram.forget", json!({}));
    reply("said while disconnected");
    thread::sleep(Duration::from_millis(1500));
    bot.fail_sends(0);
    let connected = server.view("telegram.connect", json!({"bot_token": TOKEN}));
    let code = connected["result"]["code"].as_str().unwrap().to_string();
    bot.push(private_text(5, 20, &code));
    wait_until(
        || {
            bot.texts()
                .iter()
                .filter(|text| text.contains("Paired"))
                .count()
                == 2
        },
        "paired again",
    );
    reply("said after pairing");
    wait_until(
        || {
            bot.texts()
                .iter()
                .any(|text| text.contains("said after pairing"))
        },
        "new reply",
    );
    let texts = bot.texts().join("\n");
    assert!(!texts.contains("waiting when forgotten"), "{texts}");
    assert!(!texts.contains("said while disconnected"), "{texts}");
}

/// The phone button and Forget must be there while Telegram is out of reach.
#[test]
fn a_restart_answers_the_app_while_telegram_hangs() {
    let (bot, store, mut server) = setup();
    let _ = connect_pair(&bot, &server, TOKEN);
    bot.hang_updates(true);
    let start = Instant::now();
    server.restart(&bot, &store);
    wait_until(
        || server.view("telegram.status", json!({}))["result"]["state"] == "connected",
        "status after restart",
    );
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    let status = server.view("telegram.status", json!({}));
    assert_eq!(status["result"]["bot"], "ptyra_bot", "{status}");
    bot.hang_updates(false);
}
