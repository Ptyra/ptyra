//! M66: the Slack extension against a stand-in Slack and a fake agent.

#[path = "../../../crates/ptyra/tests/support/temp.rs"]
mod temp;

use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const APP: &str = "xapp-1-TEST-not-real";
const BOT: &str = "xoxb-TEST-not-real";
const APP2: &str = "xapp-1-OTHER-not-real";
const BOT2: &str = "xoxb-OTHER-not-real";
const BAD_APP: &str = "xapp-1-BAD-not-real";
const BAD_BOT: &str = "xoxb-BAD-not-real";
const USER: &str = "U111";
const USER2: &str = "U222";
const TEAM: &str = "T111";
const TEAM2: &str = "T222";
const CHAN: &str = "D111";
const CHAN2: &str = "D222";

static NEXT: AtomicU64 = AtomicU64::new(1);

struct Slack {
    url: String,
    state: Arc<Mutex<SlackState>>,
}

struct Live {
    id: u64,
    stream: TcpStream,
}

struct SlackState {
    teams: HashMap<String, Team>,
    sockets: HashMap<String, Live>,
    sent: Vec<Value>,
    updated: Vec<Value>,
    calls: Vec<String>,
    acks: Vec<String>,
    hang: bool,
    post_429: u32,
    fail_history: u32,
    retry_after: u64,
    history: HashMap<String, Vec<Value>>,
    replies: HashMap<String, Vec<Value>>,
    next_ts: u64,
    envelope: u64,
    next_sock: u64,
}

struct Team {
    app: String,
    id: String,
    name: String,
    bot_user: String,
}

impl Slack {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}");
        let mut teams = HashMap::new();
        teams.insert(
            BOT.into(),
            Team {
                app: APP.into(),
                id: TEAM.into(),
                name: "Acme".into(),
                bot_user: "ptyra".into(),
            },
        );
        teams.insert(
            BOT2.into(),
            Team {
                app: APP2.into(),
                id: TEAM2.into(),
                name: "Other".into(),
                bot_user: "ptyra".into(),
            },
        );
        let state = Arc::new(Mutex::new(SlackState {
            teams,
            sockets: HashMap::new(),
            sent: Vec::new(),
            updated: Vec::new(),
            calls: Vec::new(),
            acks: Vec::new(),
            hang: false,
            post_429: 0,
            fail_history: 0,
            retry_after: 1,
            history: HashMap::new(),
            replies: HashMap::new(),
            next_ts: 1,
            envelope: 1,
            next_sock: 1,
        }));
        let shared = state.clone();
        thread::spawn(move || loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    let shared = shared.clone();
                    thread::spawn(move || handle(stream, shared, addr.port()));
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        });
        Self { url, state }
    }

    fn hang(&self, on: bool) {
        self.state.lock().unwrap().hang = on;
    }

    fn fail_posts(&self, n: u32, retry_after: u64) {
        let mut state = self.state.lock().unwrap();
        state.post_429 = n;
        state.retry_after = retry_after;
    }

    fn sent(&self) -> Vec<Value> {
        self.state.lock().unwrap().sent.clone()
    }

    fn texts(&self) -> Vec<String> {
        self.sent()
            .iter()
            .filter_map(|row| {
                row["blocks"][0]["text"]["text"]
                    .as_str()
                    .or_else(|| row["text"].as_str())
                    .map(str::to_string)
            })
            .collect()
    }

    fn calls(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.clone()
    }

    fn acks(&self) -> Vec<String> {
        self.state.lock().unwrap().acks.clone()
    }

    fn updated(&self) -> Vec<Value> {
        self.state.lock().unwrap().updated.clone()
    }

    fn push_history(&self, channel: &str, message: Value) {
        self.state
            .lock()
            .unwrap()
            .history
            .entry(channel.into())
            .or_default()
            .push(message);
    }

    fn push_reply(&self, thread: &str, message: Value) {
        self.state
            .lock()
            .unwrap()
            .replies
            .entry(thread.into())
            .or_default()
            .push(message);
    }

    fn deliver(&self, team: &str, event: Value) {
        self.remember(&event);
        let envelope = {
            let mut state = self.state.lock().unwrap();
            let id = format!("Ev{}", state.envelope);
            state.envelope += 1;
            json!({
                "envelope_id": id,
                "type": "events_api",
                "payload": {
                    "team_id": team,
                    "type": "event_callback",
                    "event": event
                }
            })
        };
        self.send_socket(team, &envelope);
    }

    fn remember(&self, event: &Value) {
        let ts = event["ts"].as_str().unwrap_or("");
        if let Some(thread) = event["thread_ts"].as_str() {
            if thread != ts {
                self.push_reply(thread, event.clone());
                return;
            }
        }
        if let Some(channel) = event["channel"].as_str() {
            self.push_history(channel, event.clone());
        }
    }

    fn socket_id(&self, team: &str) -> Option<u64> {
        self.state
            .lock()
            .unwrap()
            .sockets
            .get(team)
            .map(|live| live.id)
    }

    fn deliver_raw(&self, team: &str, envelope: Value) {
        self.send_socket(team, &envelope);
    }

    fn tap(&self, team: &str, user: &str, channel: &str, value: &str, ts: &str) {
        let envelope = {
            let mut state = self.state.lock().unwrap();
            let id = format!("Ev{}", state.envelope);
            state.envelope += 1;
            json!({
                "envelope_id": id,
                "type": "interactive",
                "payload": {
                    "type": "block_actions",
                    "team": {"id": team},
                    "user": {"id": user, "team_id": team},
                    "channel": {"id": channel},
                    "message": {"ts": ts, "bot_id": "B1"},
                    "actions": [{"type": "button", "value": value, "action_id": "decide"}]
                }
            })
        };
        self.send_socket(team, &envelope);
    }

    fn disconnect(&self, team: &str) {
        self.send_socket(
            team,
            &json!({"type": "disconnect", "reason": "refresh_requested"}),
        );
    }

    fn drop_socket(&self, team: &str) {
        if let Some(live) = self.state.lock().unwrap().sockets.remove(team) {
            let _ = live.stream.shutdown(std::net::Shutdown::Both);
        }
    }

    fn send_socket(&self, team: &str, value: &Value) {
        let stream = {
            let state = self.state.lock().unwrap();
            state
                .sockets
                .get(team)
                .and_then(|live| live.stream.try_clone().ok())
        };
        if let Some(mut stream) = stream {
            let _ = tungstenite_write(&mut stream, &value.to_string());
        }
    }

    fn next_ts(&self) -> String {
        let mut state = self.state.lock().unwrap();
        let n = state.next_ts;
        state.next_ts += 1;
        format!("{}.{:06}", now_secs(), n)
    }
}

fn tungstenite_write(stream: &mut TcpStream, text: &str) -> std::io::Result<()> {
    let payload = text.as_bytes();
    let mut frame = vec![0x81];
    if payload.len() < 126 {
        frame.push(payload.len() as u8);
    } else {
        frame.push(126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    stream.write_all(&frame)
}

fn handle(mut stream: TcpStream, state: Arc<Mutex<SlackState>>, port: u16) {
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
    if header.to_ascii_lowercase().contains("upgrade: websocket") {
        socket_session(stream, &header, buf, state);
        return;
    }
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
    let token = header.lines().find_map(|line| {
        line.to_ascii_lowercase()
            .strip_prefix("authorization: bearer ")
            .map(|rest| {
                let start = line.len() - rest.len();
                line[start..].trim().to_string()
            })
    });
    while state.lock().unwrap().hang {
        thread::sleep(Duration::from_millis(40));
    }
    let (status, extra, reply) = route(path, &body, token.as_deref(), &state, port);
    let bytes = reply.to_string();
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{bytes}",
        bytes.len()
    );
}

fn socket_session(
    stream: TcpStream,
    header: &str,
    already: Vec<u8>,
    state: Arc<Mutex<SlackState>>,
) {
    let key = header.lines().find_map(|line| {
        line.to_ascii_lowercase()
            .strip_prefix("sec-websocket-key:")
            .map(|_| {
                let value = line.split_once(':').map(|(_, v)| v.trim()).unwrap_or("");
                value.to_string()
            })
    });
    let Some(key) = key else {
        return;
    };
    let accept = ws_accept(&key);
    let mut stream = stream;
    let _ = write!(
        stream,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    let team = already_team(header);
    let hello = json!({"type":"hello","num_connections":1});
    let _ = tungstenite_write(&mut stream, &hello.to_string());
    let id = {
        let mut slack = state.lock().unwrap();
        let id = slack.next_sock;
        slack.next_sock += 1;
        if let Ok(clone) = stream.try_clone() {
            slack
                .sockets
                .insert(team.clone(), Live { id, stream: clone });
        }
        id
    };
    let _ = already;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    loop {
        match read_ws_text(&mut stream) {
            Ok(Some(text)) => {
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    if let Some(ack) = value["envelope_id"].as_str() {
                        state.lock().unwrap().acks.push(ack.to_string());
                    }
                }
            }
            Ok(None) => {}
            Err(_) => break,
        }
        let live = state
            .lock()
            .unwrap()
            .sockets
            .get(&team)
            .is_some_and(|live| live.id == id);
        if !live {
            break;
        }
    }
    let mut slack = state.lock().unwrap();
    if slack.sockets.get(&team).is_some_and(|live| live.id == id) {
        slack.sockets.remove(&team);
    }
}

fn already_team(header: &str) -> String {
    header
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|path| path.split("team=").nth(1))
        .unwrap_or(TEAM)
        .split('&')
        .next()
        .unwrap_or(TEAM)
        .to_string()
}

fn ws_accept(key: &str) -> String {
    let mut input = key.as_bytes().to_vec();
    input.extend_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64(&sha1(&input))
}

fn read_ws_text(stream: &mut TcpStream) -> std::io::Result<Option<String>> {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let mut hdr = [0u8; 2];
    match stream.read(&mut hdr[..1]) {
        Ok(0) => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "closed",
            ));
        }
        Ok(_) => {}
        Err(err)
            if err.kind() == std::io::ErrorKind::WouldBlock
                || err.kind() == std::io::ErrorKind::TimedOut =>
        {
            return Ok(None);
        }
        Err(err) => return Err(err),
    }
    // Finish a frame that has started even if the machine is busy.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    stream.read_exact(&mut hdr[1..])?;
    let opcode = hdr[0] & 0x0f;
    let masked = hdr[1] & 0x80 != 0;
    let mut len = (hdr[1] & 0x7f) as usize;
    if len == 126 {
        let mut ext = [0u8; 2];
        stream.read_exact(&mut ext)?;
        len = u16::from_be_bytes(ext) as usize;
    }
    let mut mask = [0u8; 4];
    if masked {
        stream.read_exact(&mut mask)?;
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload)?;
    if masked {
        for (i, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask[i % 4];
        }
    }
    if opcode == 0x8 {
        return Err(std::io::Error::other("closed"));
    }
    if opcode != 0x1 {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&payload).into_owned()))
}

fn route(
    path: &str,
    body: &str,
    token: Option<&str>,
    state: &Arc<Mutex<SlackState>>,
    port: u16,
) -> (&'static str, String, Value) {
    let method = path
        .trim_start_matches('/')
        .split('?')
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("");
    let params: Value = if body.is_empty() {
        query(path)
    } else {
        serde_json::from_str(body).unwrap_or_else(|_| query(path))
    };
    state.lock().unwrap().calls.push(method.to_string());
    let token = token.unwrap_or("");
    match method {
        "auth.test" => {
            if token == BAD_BOT {
                return (
                    "200 OK",
                    String::new(),
                    json!({"ok": false, "error": "invalid_auth"}),
                );
            }
            let slack = state.lock().unwrap();
            let Some(team) = slack.teams.get(token) else {
                return (
                    "200 OK",
                    String::new(),
                    json!({"ok": false, "error": "invalid_auth"}),
                );
            };
            (
                "200 OK",
                String::new(),
                json!({
                    "ok": true,
                    "url": format!("https://{}.slack.com/", team.name.to_lowercase()),
                    "team": team.name,
                    "user": team.bot_user,
                    "team_id": team.id,
                    "user_id": "BUSER",
                    "bot_id": "B111"
                }),
            )
        }
        "apps.connections.open" => {
            if token == BAD_APP {
                return (
                    "200 OK",
                    String::new(),
                    json!({"ok": false, "error": "invalid_auth"}),
                );
            }
            let slack = state.lock().unwrap();
            let team = slack
                .teams
                .values()
                .find(|team| team.app == token)
                .map(|team| team.id.clone());
            let Some(team) = team else {
                return (
                    "200 OK",
                    String::new(),
                    json!({"ok": false, "error": "invalid_auth"}),
                );
            };
            (
                "200 OK",
                String::new(),
                json!({"ok": true, "url": format!("ws://127.0.0.1:{port}/socket?team={team}")}),
            )
        }
        "chat.postMessage" => {
            let mut slack = state.lock().unwrap();
            if slack.post_429 > 0 {
                slack.post_429 -= 1;
                let wait = slack.retry_after;
                return (
                    "429 Too Many Requests",
                    format!("Retry-After: {wait}\r\n"),
                    json!({"ok": false, "error": "ratelimited"}),
                );
            }
            let ts = {
                let n = slack.next_ts;
                slack.next_ts += 1;
                format!("{}.{:06}", now_secs(), n)
            };
            let mut row = params.clone();
            row["ts"] = json!(ts);
            slack.sent.push(row.clone());
            // Slack's own history holds the bot's messages too.
            row["bot_id"] = json!("B111");
            row["user"] = json!("BUSER");
            row["type"] = json!("message");
            let channel = params["channel"].as_str().unwrap_or("").to_string();
            match params["thread_ts"].as_str() {
                Some(thread) => slack.replies.entry(thread.into()).or_default().push(row),
                None => slack.history.entry(channel).or_default().push(row),
            }
            (
                "200 OK",
                String::new(),
                json!({"ok": true, "channel": params["channel"], "ts": ts, "message": {"ts": ts}}),
            )
        }
        "chat.update" => {
            state.lock().unwrap().updated.push(params.clone());
            (
                "200 OK",
                String::new(),
                json!({"ok": true, "channel": params["channel"], "ts": params["ts"]}),
            )
        }
        "conversations.history" => {
            let channel = params["channel"].as_str().unwrap_or("");
            let oldest = params["oldest"].as_str().unwrap_or("0");
            if !oldest.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                return (
                    "200 OK",
                    String::new(),
                    json!({"ok": false, "error": "invalid_ts_oldest"}),
                );
            }
            let mut slack = state.lock().unwrap();
            if slack.fail_history > 0 {
                slack.fail_history -= 1;
                return ("500 Server Error", String::new(), json!("down"));
            }
            let mut messages: Vec<Value> = slack
                .history
                .get(channel)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|row| row["thread_ts"].as_str().is_none() || row["thread_ts"] == row["ts"])
                .filter(|row| row["ts"].as_str().unwrap_or("") > oldest)
                .collect();
            messages.sort_by(|a, b| b["ts"].as_str().cmp(&a["ts"].as_str()));
            (
                "200 OK",
                String::new(),
                json!({"ok": true, "messages": messages, "has_more": false}),
            )
        }
        "conversations.replies" => {
            let ts = params["ts"].as_str().unwrap_or("");
            let oldest = params["oldest"].as_str().unwrap_or("0");
            if !oldest.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                return (
                    "200 OK",
                    String::new(),
                    json!({"ok": false, "error": "invalid_ts_oldest"}),
                );
            }
            let slack = state.lock().unwrap();
            let messages: Vec<Value> = slack
                .replies
                .get(ts)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|row| row["ts"].as_str().unwrap_or("") > oldest)
                .collect();
            (
                "200 OK",
                String::new(),
                json!({"ok": true, "messages": messages, "has_more": false}),
            )
        }
        _ => (
            "200 OK",
            String::new(),
            json!({"ok": false, "error": method}),
        ),
    }
}

fn query(path: &str) -> Value {
    let mut map = serde_json::Map::new();
    if let Some((_, q)) = path.split_once('?') {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                map.insert(k.into(), json!(v));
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
    fn start(slack: &Slack, store: &Path) -> Self {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = temp::dir().join(format!("s{n}"));
        let home = dir.join("home");
        let state = dir.join("state");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&state).unwrap();
        fs::write(home.join(".zshrc"), "").unwrap();
        let socket = dir.join("test.sock").display().to_string();
        let child = spawn(&home, &state, &socket, slack, store);
        wait_until(|| Path::new(&socket).exists(), "socket");
        Self {
            child,
            dir,
            home,
            state,
            socket,
        }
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
        let from = self.dir.join("package-slack");
        fs::create_dir_all(&from).unwrap();
        let mut manifest: Value = serde_json::from_str(include_str!("../extension.json")).unwrap();
        manifest.as_object_mut().unwrap().remove("build");
        fs::copy(env!("CARGO_BIN_EXE_slack"), from.join("slack")).unwrap();
        fs::write(from.join("extension.json"), manifest.to_string()).unwrap();
        let installed = self.view("extension.install", json!({"name": "slack", "from": from}));
        assert!(installed.get("error").is_none(), "{installed}");
        wait_until(|| slack_started(&self.socket), "slack running");
    }

    fn data_dir(&self) -> PathBuf {
        if cfg!(target_os = "macos") {
            self.home.join("Library/Application Support/ptyra")
        } else {
            self.home.join(".local/state/ptyra")
        }
    }

    fn slack_json(&self) -> PathBuf {
        self.data_dir().join("slack.json")
    }

    fn turn_on(&self, pane: &str, chat: &str) {
        let on = self.view("pane.remote", json!({"pane": pane, "to": chat}));
        assert!(on.get("error").is_none(), "{on}");
    }

    fn split(&self) -> String {
        let pane = self.pane();
        let split = self.view("pane.split", json!({"pane": pane, "direction": "right"}));
        split["result"]["id"]
            .as_str()
            .or_else(|| split["result"]["pane"].as_str())
            .unwrap_or("")
            .to_string()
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

fn spawn(home: &Path, state: &Path, socket: &str, slack: &Slack, store: &Path) -> Child {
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
        .env("PTYRA_SLACK_API", &slack.url)
        .env("PTYRA_SLACK_STORE", store)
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

fn slack_started(socket: &str) -> bool {
    let listed: Value =
        serde_json::from_str(&rpc(socket, "extension.list", "{}")).unwrap_or(Value::Null);
    listed["result"]["extensions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|ext| {
            ext["name"] == "slack"
                && ext["claimed"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|method| method == "slack.status")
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
report("idle")
fd = sys.stdin.fileno()
old = termios.tcgetattr(fd)
ttylib.setraw(fd)
out = open({:?}, "ab")
flag = {:?}
import threading
def watch():
    while True:
        try:
            state = open(flag).read().strip()
        except FileNotFoundError:
            state = ""
        if state:
            report(state)
            open(flag, "w").write("")
        time.sleep(0.05)
threading.Thread(target=watch, daemon=True).start()
print("AGENT-READY", flush=True)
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
            server
                .dir
                .join(format!("report-{pane}"))
                .display()
                .to_string(),
            capture.display().to_string(),
            server
                .dir
                .join(format!("state-{pane}"))
                .display()
                .to_string()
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

fn setup() -> (Slack, PathBuf, Server) {
    let slack = Slack::start();
    let store = temp::dir().join(format!("slack-store-{}", NEXT.load(Ordering::SeqCst)));
    fs::create_dir_all(&store).unwrap();
    let server = Server::start(&slack, &store);
    wait_until(
        || rpc(&server.socket, "pane.list", "{}").contains("\"id\""),
        "pane",
    );
    server.install();
    (slack, store, server)
}

fn connect_pair(
    slack: &Slack,
    server: &Server,
    app: &str,
    bot: &str,
    team: &str,
    user: &str,
    channel: &str,
) -> String {
    let connected = server.view("slack.connect", json!({"app_token": app, "bot_token": bot}));
    assert!(connected.get("error").is_none(), "{connected}");
    let code = connected["result"]["code"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(!code.is_empty(), "{connected}");
    wait_until(
        || slack.state.lock().unwrap().sockets.contains_key(team),
        "socket open",
    );
    let ts = slack.next_ts();
    slack.deliver(team, im(user, channel, &code, &ts, None));
    wait_until(
        || slack.texts().iter().any(|text| text.contains("Paired")),
        "paired reply",
    );
    code
}

fn im(user: &str, channel: &str, text: &str, ts: &str, thread: Option<&str>) -> Value {
    let mut event = json!({
        "type": "message",
        "channel": channel,
        "user": user,
        "text": text,
        "ts": ts,
        "event_ts": ts,
        "channel_type": "im"
    });
    if let Some(thread) = thread {
        event["thread_ts"] = json!(thread);
    }
    event
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn captured(path: &Path) -> String {
    String::from_utf8_lossy(&fs::read(path).unwrap_or_default()).into_owned()
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn base64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let n = ((chunk[0] as u32) << 16)
            | ((chunk.get(1).copied().unwrap_or(0) as u32) << 8)
            | (chunk.get(2).copied().unwrap_or(0) as u32);
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(T[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(T[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[test]
fn process_exits_when_the_server_fd_closes() {
    let dir = temp::dir().join(format!("fd{}", NEXT.fetch_add(1, Ordering::SeqCst)));
    let home = dir.join("home");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join(".zshrc"), "").unwrap();
    let (ours, theirs) = UnixStream::pair().unwrap();
    let fd = theirs.as_raw_fd();
    let mut command = Command::new(env!("CARGO_BIN_EXE_slack"));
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
    let mut child = command.spawn().expect("slack");
    drop(theirs);
    thread::sleep(Duration::from_millis(200));
    drop(ours);
    let start = Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            assert!(
                start.elapsed() < Duration::from_secs(2),
                "exit took {:?}",
                start.elapsed()
            );
            return;
        }
        if start.elapsed() > Duration::from_secs(5) {
            let _ = child.kill();
            panic!("slack stayed up after fd 3 closed");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn status_returns_while_slack_hangs() {
    let (slack, _store, server) = setup();
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    slack.hang(true);
    thread::sleep(Duration::from_millis(200));
    let start = Instant::now();
    let status = server.view("slack.status", json!({}));
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "status waited {:?}",
        start.elapsed()
    );
    assert_eq!(
        status["result"]["workspaces"][0]["state"], "connected",
        "{status}"
    );
    slack.hang(false);
}

#[test]
fn the_manifest_link_names_the_app_ptyra() {
    let (_slack, _store, server) = setup();
    let status = server.view("slack.status", json!({}));
    let link = status["result"]["link"].as_str().unwrap_or("");
    assert!(
        link.starts_with("https://api.slack.com/apps?new_app=1&manifest_json="),
        "{link}"
    );
    let encoded = link.split("manifest_json=").nth(1).unwrap_or("");
    let decoded = url_decode(encoded);
    assert!(
        decoded.contains("\"name\":\"ptyra\"") || decoded.contains("\"name\": \"ptyra\""),
        "{decoded}"
    );
    assert!(decoded.contains("im:history"), "{decoded}");
    assert!(decoded.contains("chat:write"), "{decoded}");
    assert!(decoded.contains("message.im"), "{decoded}");
    assert!(decoded.contains("socket_mode_enabled"), "{decoded}");
}

#[test]
fn a_bad_token_never_reaches_slack() {
    let (slack, _store, server) = setup();
    let refused = server.view(
        "slack.connect",
        json!({"app_token": "xapp-1-bad\nurl", "bot_token": BOT}),
    );
    assert!(refused.get("error").is_some(), "{refused}");
    thread::sleep(Duration::from_millis(200));
    assert!(slack.calls().is_empty(), "{:?}", slack.calls());
}

#[test]
fn pair_send_and_reply() {
    let (slack, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let ts = slack.next_ts();
    slack.deliver(TEAM, im(USER, CHAN, "IBAI: hello from phone", &ts, None));
    wait_until(
        || captured(&capture).contains("hello from phone"),
        "agent received the message",
    );
    wait_until(
        || {
            slack
                .texts()
                .iter()
                .any(|text| text.contains("Sent to claude in IBAI"))
        },
        "sent confirmation",
    );
    let token = fs::read_to_string(server.dir.join(format!("report-{pane}"))).unwrap();
    let reply = rpc(
        &server.socket,
        "agent.event",
        &json!({"token": token.trim(), "kind": "reply", "text": "Added 14 tests, all pass."})
            .to_string(),
    );
    assert!(reply.contains("result"), "{reply}");
    wait_until(
        || {
            slack
                .texts()
                .iter()
                .any(|text| text.contains("Added 14 tests, all pass."))
        },
        "reply reached slack",
    );
    let posted = slack.sent();
    let row = posted
        .iter()
        .find(|row| {
            row["blocks"][0]["text"]["text"]
                .as_str()
                .is_some_and(|text| text.contains("Added 14 tests"))
        })
        .unwrap();
    assert_eq!(row["blocks"][0]["text"]["type"], "plain_text", "{row}");
    assert_eq!(row["blocks"][0]["text"]["emoji"], false, "{row}");
    assert_eq!(row["blocks"][0]["expand"], true, "{row}");
    assert_eq!(row["unfurl_links"], false, "{row}");
    assert_eq!(row["unfurl_media"], false, "{row}");
}

#[test]
fn yes_answers_a_question() {
    question_answer(true);
}

#[test]
fn no_answers_a_question() {
    question_answer(false);
}

fn question_answer(allow: bool) {
    let (slack, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    start_agent(&server, &pane, &server.dir.join("capture"));
    let token = fs::read_to_string(server.dir.join(format!("report-{pane}"))).unwrap();
    let asked = rpc(
        &server.socket,
        "agent.event",
        &json!({
            "token": token.trim(),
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
            slack.sent().iter().any(|row| {
                row["blocks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|block| block["type"] == "actions")
                    && row["blocks"][0]["text"]["text"]
                        .as_str()
                        .is_some_and(|text| text.contains("git push origin main"))
            })
        },
        "question with buttons",
    );
    let ts = slack
        .sent()
        .iter()
        .find(|row| {
            row["blocks"][0]["text"]["text"]
                .as_str()
                .is_some_and(|text| text.contains("git push origin main"))
        })
        .and_then(|row| row["ts"].as_str())
        .unwrap()
        .to_string();
    let value = if allow {
        format!("allow:{qid}")
    } else {
        format!("deny:{qid}")
    };
    slack.tap(TEAM, USER, CHAN, &value, &ts);
    let want = if allow { "allow" } else { "deny" };
    wait_until(
        || {
            rpc(
                &server.socket,
                "agent.decision",
                &json!({"token": token.trim(), "id": qid}).to_string(),
            )
            .contains(&format!(r#""decision":"{want}""#))
        },
        "decided",
    );
    wait_until(|| !slack.updated().is_empty(), "buttons removed");
}

#[test]
fn a_late_yes_does_nothing() {
    let (slack, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    start_agent(&server, &pane, &server.dir.join("capture"));
    let token = fs::read_to_string(server.dir.join(format!("report-{pane}"))).unwrap();
    let asked = rpc(
        &server.socket,
        "agent.event",
        &json!({"token": token.trim(), "kind": "question", "tool": "Bash", "text": "ls"})
            .to_string(),
    );
    let qid = serde_json::from_str::<Value>(&asked).unwrap()["result"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    wait_until(
        || {
            slack.sent().iter().any(|row| {
                row["blocks"][0]["text"]["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("ls"))
            })
        },
        "question",
    );
    // A later report closes the question. A Yes after that must not allow it.
    fs::write(server.dir.join(format!("state-{pane}")), "done").unwrap();
    wait_until(
        || {
            rpc(
                &server.socket,
                "agent.decision",
                &json!({"token": token.trim(), "id": qid}).to_string(),
            )
            .contains(r#""decision":"closed""#)
        },
        "question closed",
    );
    slack.tap(TEAM, USER, CHAN, &format!("allow:{qid}"), "1.0");
    thread::sleep(Duration::from_millis(600));
    let decision = rpc(
        &server.socket,
        "agent.decision",
        &json!({"token": token.trim(), "id": qid}).to_string(),
    );
    assert!(decision.contains(r#""decision":"closed""#), "{decision}");
}

#[test]
fn two_workspaces_do_not_see_each_other() {
    let (slack, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "gateway"}));
    let other = server.split();
    assert!(!other.is_empty(), "split failed");
    server.view("pane.rename", json!({"pane": other, "title": "secret"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    let _ = connect_pair(&slack, &server, APP2, BOT2, TEAM2, USER2, CHAN2);
    server.turn_on(&pane, "slack/T111");
    server.turn_on(&other, "slack/T222");
    start_agent(&server, &pane, &server.dir.join("c1"));
    start_agent(&server, &other, &server.dir.join("c2"));
    let ts = slack.next_ts();
    slack.deliver(TEAM, im(USER, CHAN, "panes", &ts, None));
    wait_until(
        || slack.texts().iter().any(|text| text.contains("gateway")),
        "first list",
    );
    let listed = slack.texts().join("\n");
    assert!(!listed.contains("secret"), "{listed}");
    let ts = slack.next_ts();
    slack.deliver(TEAM, im(USER, CHAN, "secret: hi", &ts, None));
    wait_until(
        || {
            slack
                .texts()
                .iter()
                .any(|text| text.contains("No pane called secret here."))
        },
        "hidden pane",
    );
    thread::sleep(Duration::from_millis(400));
    assert!(!captured(&server.dir.join("c2")).contains("hi"));
}

#[test]
fn tokens_from_two_workspaces_are_shown() {
    let (slack, _store, server) = setup();
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    let ts = slack.next_ts();
    slack.deliver_raw(
        TEAM,
        json!({
            "envelope_id": "EvMismatch",
            "type": "events_api",
            "payload": {
                "team_id": TEAM2,
                "type": "event_callback",
                "event": im(USER, CHAN, "panes", &ts, None)
            }
        }),
    );
    wait_until(
        || {
            let status = server.view("slack.status", json!({}));
            status["result"]["workspaces"][0]["error"]
                .as_str()
                .is_some_and(|error| error.contains("These tokens belong to different workspaces"))
        },
        "mismatch shown",
    );
}

#[test]
fn a_question_shows_the_whole_command() {
    let (slack, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    start_agent(&server, &pane, &server.dir.join("capture"));
    let token = fs::read_to_string(server.dir.join(format!("report-{pane}"))).unwrap();
    let command = format!("echo {} \u{202e}hidden", "x".repeat(40));
    let _ = rpc(
        &server.socket,
        "agent.event",
        &json!({"token": token.trim(), "kind": "question", "tool": "Bash", "text": command})
            .to_string(),
    );
    wait_until(
        || {
            slack.sent().iter().any(|row| {
                let text = row["blocks"][0]["text"]["text"].as_str().unwrap_or("");
                text.contains("\\u{202e}")
                    && row["blocks"][0]["expand"] == true
                    && row["blocks"][0]["text"]["emoji"] == false
            })
        },
        "visible command",
    );
}

#[test]
fn typed_slack_markup_reaches_the_agent() {
    let (slack, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let ts = slack.next_ts();
    slack.deliver(
        TEAM,
        im(
            USER,
            CHAN,
            "IBAI: use &amp; &lt;tag&gt; <https://ex.test/a> :smile:",
            &ts,
            None,
        ),
    );
    wait_until(
        || captured(&capture).contains("use & <tag> https://ex.test/a"),
        "unescaped text",
    );
}

#[test]
fn a_thread_reply_after_sleep_is_read() {
    let (slack, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let ts = slack.next_ts();
    slack.deliver(TEAM, im(USER, CHAN, "IBAI: first", &ts, None));
    wait_until(|| captured(&capture).contains("first"), "first");
    wait_until(
        || {
            slack
                .texts()
                .iter()
                .any(|text| text.contains("Sent to claude"))
        },
        "sent",
    );
    let parent = slack
        .sent()
        .iter()
        .rev()
        .find(|row| {
            row["blocks"][0]["text"]["text"]
                .as_str()
                .is_some_and(|text| text.contains("IBAI") || text.contains("Sent"))
        })
        .and_then(|row| row["ts"].as_str())
        .unwrap()
        .to_string();
    slack.drop_socket(TEAM);
    let reply_ts = format!("{}.000200", now_secs());
    slack.push_reply(
        &parent,
        im(USER, CHAN, "fix the gap too", &reply_ts, Some(&parent)),
    );
    wait_until(
        || slack.state.lock().unwrap().sockets.contains_key(TEAM),
        "reconnected",
    );
    wait_until(
        || captured(&capture).contains("fix the gap too"),
        "thread reply typed",
    );
}

#[test]
fn ignored_senders_write_nothing() {
    let (slack, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let before = captured(&capture);
    let ts = slack.next_ts();
    slack.deliver(TEAM, im("U999", CHAN, "IBAI: stranger", &ts, None));
    let mut bot = im(USER, CHAN, "IBAI: bot", &slack.next_ts(), None);
    bot["bot_id"] = json!("B999");
    slack.deliver(TEAM, bot);
    let mut channel = im(USER, "C999", "IBAI: channel", &slack.next_ts(), None);
    channel["channel_type"] = json!("channel");
    slack.deliver(TEAM, channel);
    let mut edit = im(USER, CHAN, "IBAI: edit", &slack.next_ts(), None);
    edit["subtype"] = json!("message_changed");
    slack.deliver(TEAM, edit);
    slack.deliver_raw(
        TEAM,
        json!({
            "envelope_id": "EvWrongTeam",
            "type": "events_api",
            "payload": {
                "team_id": TEAM2,
                "type": "event_callback",
                "event": im(USER, CHAN, "IBAI: wrong team", &slack.next_ts(), None)
            }
        }),
    );
    thread::sleep(Duration::from_millis(800));
    assert_eq!(captured(&capture), before, "{}", captured(&capture));
}

#[test]
fn a_repeated_delivery_is_typed_once() {
    let (slack, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let ts = slack.next_ts();
    let event = im(USER, CHAN, "IBAI: once only", &ts, None);
    slack.deliver(TEAM, event.clone());
    wait_until(|| captured(&capture).contains("once only"), "first");
    wait_until(|| !slack.acks().is_empty(), "acked");
    slack.deliver(TEAM, event);
    thread::sleep(Duration::from_millis(800));
    assert_eq!(captured(&capture).matches("once only").count(), 1);
}

#[test]
fn a_disconnect_and_a_drop_lose_nothing() {
    let (slack, _store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let before = slack.socket_id(TEAM);
    slack.disconnect(TEAM);
    wait_until(
        || slack.socket_id(TEAM).is_some() && slack.socket_id(TEAM) != before,
        "after disconnect",
    );
    let ts = slack.next_ts();
    slack.deliver(TEAM, im(USER, CHAN, "IBAI: after refresh", &ts, None));
    wait_until(
        || captured(&capture).contains("after refresh"),
        "after refresh",
    );
    slack.drop_socket(TEAM);
    wait_until(
        || slack.state.lock().unwrap().sockets.contains_key(TEAM),
        "after drop",
    );
    let ts = slack.next_ts();
    slack.push_history(CHAN, im(USER, CHAN, "IBAI: after drop", &ts, None));
    slack.deliver(TEAM, im(USER, CHAN, "IBAI: after drop", &ts, None));
    wait_until(
        || captured(&capture).contains("after drop"),
        "after drop typed",
    );
    thread::sleep(Duration::from_millis(500));
    assert_eq!(captured(&capture).matches("after drop").count(), 1);
}

#[test]
fn a_four_minute_gap_arrives_and_a_six_minute_gap_is_counted() {
    let (slack, store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    slack.drop_socket(TEAM);
    let paired_at = now_secs();
    fs::write(store.join("now"), (paired_at + 360).to_string()).unwrap();
    let recent = format!("{}.000100", paired_at + 120);
    let old = format!("{}.000200", paired_at + 50);
    slack.push_history(CHAN, im(USER, CHAN, "IBAI: four minutes", &recent, None));
    slack.push_history(CHAN, im(USER, CHAN, "IBAI: six minutes", &old, None));
    wait_until(
        || slack.state.lock().unwrap().sockets.contains_key(TEAM),
        "reconnected",
    );
    wait_until(
        || captured(&capture).contains("four minutes"),
        "four minutes",
    );
    wait_until(
        || {
            slack
                .texts()
                .iter()
                .any(|text| text.contains("older than 5 minutes"))
        },
        "old counted",
    );
    assert!(!captured(&capture).contains("six minutes"));
    let texts = slack.texts().join("\n");
    assert!(texts.contains("Skipped 1 message older"), "{texts}");
}

#[test]
fn a_429_waits_its_retry_after() {
    let (slack, _store, server) = setup();
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    slack.fail_posts(1, 1);
    let start = Instant::now();
    let ts = slack.next_ts();
    slack.deliver(TEAM, im(USER, CHAN, "panes", &ts, None));
    wait_until(
        || {
            slack
                .texts()
                .iter()
                .any(|text| text.contains("Chat is off in every pane"))
        },
        "panes after 429",
    );
    assert!(
        start.elapsed() >= Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn forget_of_one_workspace_leaves_the_other() {
    let (slack, store, server) = setup();
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    let _ = connect_pair(&slack, &server, APP2, BOT2, TEAM2, USER2, CHAN2);
    let forgotten = server.view("slack.forget", json!({"id": TEAM}));
    assert!(forgotten.get("error").is_none(), "{forgotten}");
    let status = server.view("slack.status", json!({}));
    let ids: Vec<_> = status["result"]["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    assert_eq!(ids, vec![TEAM2], "{status}");
    let ts = slack.next_ts();
    slack.deliver(TEAM2, im(USER2, CHAN2, "panes", &ts, None));
    wait_until(
        || {
            slack
                .texts()
                .iter()
                .any(|text| text.contains("Chat is off in every pane"))
        },
        "other still works",
    );
    let _ = store;
}

#[test]
fn a_failed_save_is_an_error() {
    let (slack, _store, server) = setup();
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    assert!(server.slack_json().exists(), "slack.json missing");
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    server.turn_on(&pane, "slack/T111");
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let dir = server.data_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    let ts = slack.next_ts();
    let event = im(USER, CHAN, "IBAI: should not arrive", &ts, None);
    // The pairing message's own acknowledgement comes first.
    wait_until(|| slack.acks().len() == 1, "pairing acknowledged");
    let acks = slack.acks().len();
    slack.deliver(TEAM, event.clone());
    thread::sleep(Duration::from_millis(1200));
    let status = server.view("slack.status", json!({}));
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!captured(&capture).contains("should not arrive"));
    assert!(
        status["result"]["workspaces"][0]["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty()),
        "{status}"
    );
    // Not acknowledged, so Slack sends it again, and this time it is typed.
    assert_eq!(slack.acks().len(), acks);
    slack.deliver(TEAM, event);
    wait_until(
        || captured(&capture).contains("should not arrive"),
        "typed on the second delivery",
    );
    let status = server.view("slack.status", json!({}));
    assert!(
        status["result"]["workspaces"][0]["error"].is_null(),
        "{status}"
    );
}

/// One paired workspace with an idle agent in a pane called IBAI.
fn ready() -> (Slack, PathBuf, Server, String, PathBuf) {
    let (slack, store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    (slack, store, server, pane, capture)
}

fn agent_event(server: &Server, pane: &str, kind: &str, text: &str) -> Value {
    let token = fs::read_to_string(server.dir.join(format!("report-{pane}"))).unwrap();
    let params = json!({"token": token, "kind": kind, "tool": "Bash", "text": text});
    serde_json::from_str(&rpc(&server.socket, "agent.event", &params.to_string())).unwrap()
}

#[test]
fn a_tap_does_not_break_catching_up() {
    let (slack, _store, _server, _pane, capture) = ready();
    slack.tap(TEAM, USER, CHAN, "allow:gone", "1.000001");
    wait_until(|| !slack.updated().is_empty(), "tap answered");
    slack.drop_socket(TEAM);
    slack.push_history(
        CHAN,
        im(USER, CHAN, "IBAI: while away", &slack.next_ts(), None),
    );
    wait_until(|| captured(&capture).contains("while away"), "caught up");
}

#[test]
fn catching_up_is_tried_again() {
    let (slack, _store, _server, _pane, capture) = ready();
    slack.state.lock().unwrap().fail_history = 1;
    let before = slack.socket_id(TEAM);
    slack.drop_socket(TEAM);
    slack.push_history(
        CHAN,
        im(USER, CHAN, "IBAI: missed one", &slack.next_ts(), None),
    );
    wait_until(
        || slack.socket_id(TEAM).is_some() && slack.socket_id(TEAM) != before,
        "reconnected",
    );
    wait_until(
        || slack.state.lock().unwrap().fail_history == 0,
        "failed once",
    );
    // A newer message must not hide the older one that is still missing.
    slack.deliver(TEAM, im(USER, CHAN, "panes", &slack.next_ts(), None));
    wait_until(
        || captured(&capture).contains("missed one"),
        "caught up later",
    );
    assert_eq!(captured(&capture).matches("missed one").count(), 1);
}

#[test]
fn forget_can_be_tried_again() {
    let (slack, store, server) = setup();
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    fs::set_permissions(&store, fs::Permissions::from_mode(0o555)).unwrap();
    let failed = server.view("slack.forget", json!({"id": TEAM}));
    fs::set_permissions(&store, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(failed.get("error").is_some(), "{failed}");
    let again = server.view("slack.forget", json!({"id": TEAM}));
    assert!(again.get("error").is_none(), "{again}");
    assert!(!store.join(TEAM).exists());
    let status = server.view("slack.status", json!({}));
    assert_eq!(status["result"]["workspaces"], json!([]), "{status}");
}

#[test]
fn a_reload_does_not_repeat_old_replies() {
    let (slack, _store, server, pane, _capture) = ready();
    let count = |what: &str| {
        let texts = slack.texts();
        texts.iter().filter(|text| text.contains(what)).count()
    };
    agent_event(&server, &pane, "reply", "first answer");
    wait_until(|| count("first answer") == 1, "first reply");
    let before = slack.socket_id(TEAM);
    let reloaded = server.view("extension.reload", json!({"name": "slack"}));
    assert!(reloaded.get("error").is_none(), "{reloaded}");
    wait_until(
        || slack.socket_id(TEAM).is_some() && slack.socket_id(TEAM) != before,
        "reloaded",
    );
    thread::sleep(Duration::from_millis(1500));
    agent_event(&server, &pane, "reply", "second answer");
    wait_until(|| count("second answer") == 1, "second reply");
    assert_eq!(count("first answer"), 1, "{:?}", slack.texts());
}

#[test]
fn the_notification_does_not_hold_the_reply() {
    let (slack, _store, server, pane, _capture) = ready();
    let long = format!("private-start {}", "x".repeat(4000));
    agent_event(&server, &pane, "reply", &long);
    let parts = || -> Vec<Value> {
        let sent = slack.sent();
        let is_part = |row: &&Value| {
            let shown = row["blocks"][0]["text"]["text"].as_str().unwrap_or("");
            shown.contains("private-start") || shown.contains("xxx")
        };
        sent.iter().filter(is_part).cloned().collect()
    };
    wait_until(|| parts().len() >= 2, "both parts");
    for row in parts() {
        assert_eq!(row["text"], json!("IBAI is done."), "{row}");
    }
}

#[test]
fn a_held_message_is_answered_in_its_thread() {
    let (slack, _store, server, pane, capture) = ready();
    fs::write(server.dir.join(format!("state-{pane}")), "working").unwrap();
    wait_until(
        || rpc(&server.socket, "pane.list", "{}").contains("working"),
        "working",
    );
    let root = slack.next_ts();
    slack.deliver(
        TEAM,
        im(
            USER,
            CHAN,
            "IBAI: later please",
            &slack.next_ts(),
            Some(&root),
        ),
    );
    let threaded = |what: &str| {
        let sent = slack.sent();
        sent.iter().any(|row| {
            row["thread_ts"] == json!(root)
                && row["blocks"][0]["text"]["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(what))
        })
    };
    wait_until(|| threaded("IBAI"), "held note in the thread");
    fs::write(server.dir.join(format!("state-{pane}")), "done").unwrap();
    wait_until(|| captured(&capture).contains("later please"), "typed");
    agent_event(&server, &pane, "reply", "here you go");
    wait_until(|| threaded("here you go"), "reply in the thread");
    // The thread now belongs to that pane.
    slack.deliver(
        TEAM,
        im(USER, CHAN, "one more", &slack.next_ts(), Some(&root)),
    );
    wait_until(|| captured(&capture).contains("one more"), "thread reply");
}

#[test]
fn what_waits_is_not_sent_after_the_pane_changes_chat() {
    let (slack, _store, server, pane, _capture) = ready();
    // Slack asks for a pause, so what the agent says next waits.
    let tries = || {
        let calls = slack.calls();
        calls.iter().filter(|c| *c == "chat.postMessage").count()
    };
    let before = tries();
    slack.fail_posts(1, 3);
    agent_event(&server, &pane, "reply", "waiting reply");
    agent_event(&server, &pane, "question", "waiting question");
    wait_until(|| tries() > before, "first try");
    thread::sleep(Duration::from_millis(800));
    server.turn_on(&pane, "slack/T222");
    thread::sleep(Duration::from_millis(4500));
    let texts = slack.texts().join("\n");
    assert!(!texts.contains("waiting"), "{texts}");
    // The queue is still alive.
    slack.deliver(TEAM, im(USER, CHAN, "panes", &slack.next_ts(), None));
    wait_until(
        || {
            slack
                .texts()
                .iter()
                .any(|text| text.contains("Chat is off"))
        },
        "still answering",
    );
}

#[test]
fn an_idle_connection_writes_nothing() {
    let (_slack, _store, server, _pane, _capture) = ready();
    thread::sleep(Duration::from_millis(1500));
    let at = || {
        let meta = fs::metadata(server.slack_json()).unwrap();
        std::os::unix::fs::MetadataExt::ino(&meta)
    };
    let before = at();
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(at(), before, "slack.json was written again");
}

#[test]
fn no_token_or_text_is_in_any_file() {
    let (slack, store, server) = setup();
    let pane = server.pane();
    server.view("pane.rename", json!({"pane": pane, "title": "IBAI"}));
    let _ = connect_pair(&slack, &server, APP, BOT, TEAM, USER, CHAN);
    server.turn_on(&pane, "slack/T111");
    let capture = server.dir.join("capture");
    start_agent(&server, &pane, &capture);
    let ts = slack.next_ts();
    slack.deliver(TEAM, im(USER, CHAN, "IBAI: secret-phrase-xyz", &ts, None));
    wait_until(|| captured(&capture).contains("secret-phrase-xyz"), "typed");
    let token = fs::read_to_string(server.dir.join(format!("report-{pane}"))).unwrap();
    let _ = rpc(
        &server.socket,
        "agent.event",
        &json!({"token": token.trim(), "kind": "reply", "text": "reply-secret-xyz"}).to_string(),
    );
    wait_until(
        || {
            slack
                .texts()
                .iter()
                .any(|text| text.contains("reply-secret-xyz"))
        },
        "reply reached slack",
    );
    let mut hits = Vec::new();
    walk(&server.home, &mut hits);
    walk(&server.state, &mut hits);
    for path in hits {
        if path.starts_with(&store) {
            continue;
        }
        if path
            .components()
            .any(|part| matches!(part.as_os_str().to_str(), Some("pty_in") | Some("pty_out")))
        {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap_or_default();
        assert!(!text.contains(APP), "{} {text}", path.display());
        assert!(!text.contains(BOT), "{} {text}", path.display());
        assert!(
            !text.contains("secret-phrase-xyz"),
            "{} {text}",
            path.display()
        );
        assert!(
            !text.contains("reply-secret-xyz"),
            "{} {text}",
            path.display()
        );
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn url_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
