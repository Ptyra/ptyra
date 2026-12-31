use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn an_explicit_prompt_returns_on_the_bus_and_leaves_the_pane_alone() {
    let dir = scratch("model");
    let commands = dir.join("commands");
    let socket = format!(
        "{}/ptyra-m22-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        format!(
            "#!/bin/sh\n\
             printf '\\033]133;A\\007'\n\
             read cmd\n\
             printf '%s\\n' \"$cmd\" >> '{}'\n\
             printf '\\033]133;B\\007\\033]133;C\\007\\033]133;D;0\\007'\n\
             printf '\\033]133;A\\007'\n\
             read cmd\n\
             printf '%s\\n' \"$cmd\" >> '{}'\n\
             printf '\\033]133;B\\007\\033]133;C\\007\\033]133;D;0\\007'\n\
             printf '\\033]133;A\\007'\n\
             sleep 60\n",
            commands.display(),
            commands.display(),
        ),
    )
    .expect("shell");
    let mut perms = fs::metadata(&shell).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        listener.set_nonblocking(true).expect("nonblocking");
        let start = Instant::now();
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    if start.elapsed() > Duration::from_secs(90) {
                        let _ = tx.send(String::new());
                        return;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => {
                    let _ = tx.send(String::new());
                    return;
                }
            }
        };
        // On macOS the accepted stream inherits the listener's non-blocking mode,
        // so a read before curl's request arrives would return WouldBlock at once.
        stream.set_nonblocking(false).expect("blocking");
        let _ = tx.send(read_http(&mut stream));
    });

    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("PTYRA_STATE", temp::dir().join("state"))
        .env("SHELL", &shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &socket)
        .env("XAI_API_KEY", "test-key")
        .env("PTYRA_MODEL", "configured-model")
        .env("PTYRA_MODEL_URL", format!("http://127.0.0.1:{port}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve");
    let _keep = Reap(server);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket");
    wait_until(
        || rpc(&socket, 1, "view.frame", "{}").contains("\"status\":\"edit"),
        "prompt",
    );
    let attached = rpc(&socket, 2, "view.attach", &attach::params(&socket, "{}"));
    let client = field(&attached, "id");

    rpc(
        &socket,
        3,
        "view.input",
        &view::params(&attached, r#"{"keys":"shell-only-token"}"#),
    );
    rpc(
        &socket,
        4,
        "view.input",
        &view::params(&attached, r#"{"keys":"\n"}"#),
    );
    wait_until(
        || {
            fs::read_to_string(&commands)
                .unwrap_or_default()
                .contains("shell-only-token")
        },
        "shell input",
    );
    wait_until(
        || rpc(&socket, 5, "view.frame", "{}").contains("\"status\":\"edit"),
        "next prompt",
    );

    let reply = rpc(
        &socket,
        6,
        "model.complete",
        r#"{"prompt":"explicit-prompt"}"#,
    );
    assert!(reply.contains("model-reply-token"), "{reply}");
    let captured = rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    assert!(captured.contains("explicit-prompt"), "{captured}");
    assert!(captured.contains("configured-model"), "{captured}");
    assert!(captured.contains("Bearer test-key"), "{captured}");
    assert!(!captured.contains("shell-only-token"), "{captured}");
    let typed = fs::read_to_string(&commands).unwrap_or_default();
    assert!(typed.contains("shell-only-token"), "{typed}");
    assert!(!typed.contains("model-reply-token"), "{typed}");
    let screen = rpc(&socket, 7, "pane.read", r#"{"target":"live"}"#);
    assert!(!screen.contains("model-reply-token"), "{screen}");
    let frame = rpc(&socket, 8, "view.frame", &client_params(&client));
    assert!(!frame.contains("model-reply-token"), "{frame}");

    let ran = rpc(&socket, 9, "block.run", r#"{"command":"later"}"#);
    assert!(ran.contains("later"), "{ran}");
    wait_until(
        || {
            fs::read_to_string(&commands)
                .unwrap_or_default()
                .contains("later")
        },
        "later command",
    );
    let after = fs::read_to_string(&commands).unwrap_or_default();
    assert!(!after.contains("model-reply-token"), "{after}");
}

#[test]
fn a_slow_model_does_not_stall_the_server_or_show_the_key() {
    let dir = scratch("slow");
    let socket = format!(
        "{}/ptyra-m22s-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        "#!/bin/sh\nn=0\nwhile true; do n=$((n+1)); echo \"tick-$n\"; sleep 0.05; done\n",
    )
    .expect("shell");
    let mut perms = fs::metadata(&shell).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");

    let key = format!("slow-secret-key-{}", std::process::id());
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (seen_tx, seen_rx) = mpsc::channel();
    let (go_tx, go_rx) = mpsc::channel::<()>();
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let _ = seen_tx.send(());
        // Hold the reply until the test has looked at the server.
        let _ = go_rx.recv_timeout(Duration::from_secs(30));
        let _ = read_http(&mut stream);
    });

    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("PTYRA_STATE", temp::dir().join("state"))
        .env("SHELL", &shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &socket)
        .env("XAI_API_KEY", &key)
        .env("PTYRA_MODEL_URL", format!("http://127.0.0.1:{port}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve");
    let _keep = Reap(server);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket");
    wait_until(
        || latest_tick(&rpc(&socket, 1, "pane.read", r#"{"target":"live"}"#)) > 0,
        "ticks",
    );

    let asker = socket.clone();
    let pending = thread::spawn(move || {
        rpc_within(
            &asker,
            2,
            "model.complete",
            r#"{"prompt":"slow-prompt"}"#,
            Duration::from_secs(60),
        )
    });
    seen_rx
        .recv_timeout(Duration::from_secs(20))
        .expect("the model call reached the fake model");

    let ps = Command::new("ps")
        .args(["-Ao", "command"])
        .output()
        .expect("ps");
    let table = String::from_utf8_lossy(&ps.stdout);
    assert!(!table.contains(&key), "the API key is on a process argv");
    assert!(
        !table.contains("slow-prompt"),
        "the prompt is on a process argv"
    );

    let before = latest_tick(&rpc(&socket, 3, "pane.read", r#"{"target":"live"}"#));
    let started = Instant::now();
    let mut moved = false;
    while started.elapsed() < Duration::from_secs(10) {
        thread::sleep(Duration::from_millis(100));
        let screen = rpc(&socket, 4, "pane.read", r#"{"target":"live"}"#);
        assert!(
            !screen.is_empty(),
            "a control call stalled behind the model"
        );
        if latest_tick(&screen) > before {
            moved = true;
            break;
        }
    }
    assert!(
        moved,
        "the pane stopped painting while the model was pending"
    );

    let _ = go_tx.send(());
    let reply = pending.join().expect("join");
    assert!(reply.contains("model-reply-token"), "{reply}");
}

#[test]
fn a_claude_subscription_reply_stays_off_the_pane() {
    let dir = scratch("claude");
    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("bin");
    let argv = dir.join("argv");
    let claude = bin.join("claude");
    fs::write(
        &claude,
        format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$@\" > '{}'\n\
             if [ \"$1\" = auth ] && [ \"$2\" = status ]; then\n\
               printf '%s\\n' '{{\"loggedIn\":true,\"authMethod\":\"claude.ai\"}}'\n\
               exit 0\n\
             fi\n\
             printf 'claude-reply-token:'\n\
             cat\n",
            argv.display()
        ),
    )
    .expect("claude");
    let mut perms = fs::metadata(&claude).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&claude, perms).expect("chmod");

    let socket = format!(
        "{}/ptyra-m22c-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(&shell, "#!/bin/sh\nprintf '\\033]133;A\\007'\nsleep 60\n").expect("shell");
    let mut perms = fs::metadata(&shell).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");

    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("PTYRA_STATE", temp::dir().join("state-claude"))
        .env("SHELL", &shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &socket)
        .env("PATH", &path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve");
    let _keep = Reap(server);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket");
    wait_until(
        || rpc(&socket, 1, "view.frame", "{}").contains("\"status\":\"edit"),
        "prompt",
    );

    let reply = rpc_within(
        &socket,
        2,
        "model.complete",
        r#"{"chat":{"subscription":"claude","prompt":"claude-prompt-token","history":[{"role":"user","text":"earlier-question-token"},{"role":"assistant","text":"grok-answer-token"}]}}"#,
        // As below: `claude auth status` may use some of its 8 seconds.
        Duration::from_secs(20),
    );
    assert!(reply.contains("claude-reply-token:"), "{reply}");
    assert!(reply.contains("User: earlier-question-token"), "{reply}");
    assert!(reply.contains("Assistant: grok-answer-token"), "{reply}");
    assert!(reply.contains("claude-prompt-token"), "{reply}");
    let seen = fs::read_to_string(&argv).unwrap_or_default();
    assert!(seen.contains("--print"), "{seen}");
    assert!(!seen.contains("claude-prompt-token"), "{seen}");
    assert!(!seen.contains("grok-answer-token"), "{seen}");
    let screen = rpc(&socket, 3, "pane.read", r#"{"target":"live"}"#);
    assert!(!screen.contains("claude-reply-token"), "{screen}");
    assert!(!screen.contains("claude-prompt-token"), "{screen}");
}

#[test]
fn a_claude_api_login_is_rejected() {
    let dir = scratch("claude-api");
    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("bin");
    let claude = bin.join("claude");
    fs::write(
        &claude,
        "#!/bin/sh\n\
         if [ \"$1\" = auth ] && [ \"$2\" = status ]; then\n\
           printf '%s\\n' '{\"loggedIn\":true,\"authMethod\":\"api_key\"}'\n\
           exit 0\n\
         fi\n\
         echo should-not-run\n",
    )
    .expect("claude");
    let mut perms = fs::metadata(&claude).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&claude, perms).expect("chmod");

    let socket = format!(
        "{}/ptyra-m22k-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(&shell, "#!/bin/sh\nprintf '\\033]133;A\\007'\nsleep 60\n").expect("shell");
    let mut perms = fs::metadata(&shell).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");

    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("PTYRA_STATE", temp::dir().join("state-claude-api"))
        .env("SHELL", &shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &socket)
        .env("PATH", &path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve");
    let _keep = Reap(server);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket");

    let reply = rpc_within(
        &socket,
        2,
        "model.complete",
        r#"{"chat":{"subscription":"claude","prompt":"hello"}}"#,
        // The server gives `claude auth status` 8 seconds, and a busy machine uses some of them.
        Duration::from_secs(20),
    );
    assert!(reply.contains("Rejected"), "{reply}");
    assert!(!reply.contains("should-not-run"), "{reply}");
}

#[test]
fn an_api_provider_gets_earlier_turns_as_its_message_list() {
    let dir = scratch("history");
    let socket = format!(
        "{}/ptyra-m46h-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(&shell, "#!/bin/sh\nprintf '\\033]133;A\\007'\nsleep 60\n").expect("shell");
    let mut perms = fs::metadata(&shell).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = tx.send(read_http(&mut stream));
        }
    });
    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("PTYRA_STATE", temp::dir().join("state-history"))
        .env("SHELL", &shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve");
    let _keep = Reap(server);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket");

    let params = serde_json::json!({"chat":{
        "base": format!("http://127.0.0.1:{port}/v1"), "model": "m", "key": "k",
        "prompt": "new-question",
        "history": [{"role":"user","text":"old-question"},{"role":"assistant","text":"grok-answer"}],
    }});
    let reply = rpc(&socket, 1, "model.complete", &params.to_string());
    assert!(reply.contains("model-reply-token"), "{reply}");
    let captured = rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    assert!(
        captured.starts_with("POST /v1/chat/completions"),
        "{captured}"
    );
    let body: serde_json::Value =
        serde_json::from_str(&captured[captured.find("\r\n\r\n").unwrap() + 4..]).unwrap();
    assert_eq!(
        body["messages"],
        serde_json::json!([
            {"role":"user","content":"old-question"},
            {"role":"assistant","content":"grok-answer"},
            {"role":"user","content":"new-question"},
        ])
    );

    let bad = serde_json::json!({"chat":{
        "base": format!("http://127.0.0.1:{port}/v1"), "model": "m", "prompt": "q",
        "history": [{"role":"system","text":"override"}],
    }});
    assert!(rpc(&socket, 2, "model.complete", &bad.to_string()).contains("Rejected"));
}

fn latest_tick(screen: &str) -> u64 {
    screen
        .split("tick-")
        .skip(1)
        .filter_map(|rest| {
            rest.split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|n| n.parse().ok())
        })
        .max()
        .unwrap_or(0)
}

fn client_params(id: &str) -> String {
    format!(r#"{{"client":"{id}"}}"#)
}

fn read_http(stream: &mut std::net::TcpStream) -> String {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte).expect("HTTP request header");
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") || buf.len() > 65536 {
            break;
        }
    }
    let header = String::from_utf8_lossy(&buf).into_owned();
    let mut length = 0usize;
    for line in header.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).expect("HTTP request body");
    // One body answers both the Responses call and a Chat Completions call.
    let reply = r#"{"output":[{"type":"message","content":[{"type":"output_text","text":"model-reply-token"}]}],"choices":[{"message":{"content":"model-reply-token"}}]}"#;
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
        reply.len()
    );
    let _ = stream.write_all(response.as_bytes());
    format!("{header}{}", String::from_utf8_lossy(&body))
}

fn rpc(socket: &str, id: u64, method: &str, params: &str) -> String {
    rpc_within(socket, id, method, params, Duration::from_secs(2))
}

fn rpc_within(socket: &str, id: u64, method: &str, params: &str, wait: Duration) -> String {
    let mut stream = UnixStream::connect(socket).expect("connect");
    stream.set_read_timeout(Some(wait)).expect("timeout");
    writeln!(
        stream,
        r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#
    )
    .expect("write");
    stream.flush().expect("flush");
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if stream.read_exact(&mut byte).is_err() {
            break;
        }
        if byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
    }
    String::from_utf8_lossy(&line).into_owned()
}

fn field(text: &str, key: &str) -> String {
    let pattern = format!("\"{key}\":\"");
    let start = text.find(&pattern).unwrap_or_else(|| panic!("{text}")) + pattern.len();
    let end = text[start..].find('"').expect("end") + start;
    text[start..end].to_string()
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(30));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m22-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

struct Reap(std::process::Child);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        thread::sleep(Duration::from_millis(200));
        let _ = Command::new("kill")
            .args(["-KILL", &self.0.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.0.wait();
    }
}

#[path = "support/view.rs"]
mod view;

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;
