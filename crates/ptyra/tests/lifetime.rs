#[path = "support/temp.rs"]
mod temp;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn until(seconds: u64, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(seconds));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn server_outlives_first_pane() {
    let dir = temp::dir();
    let socket = dir.join("control");
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_ptyra"))
            .arg("serve")
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", &dir)
            .env("PTYRA_GRID_DIR", &dir)
            .env("SHELL", "/bin/bash")
            .env("PTYRA_SKIP_USER_RC", "1")
            .spawn()
            .unwrap(),
    );
    let grid = dir.join(format!("ptyra-{}.grid.sock", server.0.id()));
    until(60, || {
        socket.exists() && grid.exists() && dir.join("view.secret").exists()
    });
    let call = |method: &str, params: Value| {
        let mut stream = UnixStream::connect(&socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        writeln!(
            stream,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()["result"].clone()
    };
    let first = call("pane.list", json!({}))[0]["id"].clone();
    let second = call("pane.create", json!({}))["id"].clone();
    assert_ne!(first, second);
    let since = call("events.subscribe", json!({"filter":"layout"}))["cursor"].clone();
    let exit = |pane: &Value| {
        until(5, || {
            !call("block.run", json!({"pane":pane,"command":"exit"})).is_null()
        })
    };
    exit(&first);
    until(5, || {
        let panes = call("pane.list", json!({}));
        panes[0]["id"] == second && panes[0]["aborted"] == false
    });
    // Layout events also carry each shell's OSC 7 location, so find the primary change.
    let events = call("events.subscribe", json!({"filter":"layout","since":since}));
    let primary: Vec<&Value> = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| &event["body"])
        .filter(|body| body.get("kind").is_some())
        .collect();
    assert_eq!(
        primary,
        vec![&json!({"kind":"primary","pane":second})],
        "{events}"
    );
    until(5, || {
        let result = call(
            "block.run",
            json!({"pane":second,"command":"echo alive","wait":true,"timeout":4000}),
        );
        if result.is_null() {
            return false;
        }
        assert_eq!(result["block"]["exit_code"], 0, "{result}");
        true
    });
    call("input.release", json!({"pane":second}));
    exit(&second);
    until(5, || server.0.try_wait().unwrap().is_some());
    assert!(!dir.join("view.secret").exists());
    assert!(!socket.exists());
    assert!(!grid.exists());
    assert!(!dir.join("control.pid").is_symlink());
}

fn start() -> Server {
    let root = temp::dir();
    Server(
        Command::new(env!("CARGO_BIN_EXE_ptyra"))
            .arg("serve")
            .env("PTYRA_SOCKET", root.join("control"))
            .env("PTYRA_STATE", root.join("state"))
            .env("PTYRA_GRID_DIR", root)
            .env("SHELL", "/bin/bash")
            .env("PTYRA_SKIP_USER_RC", "1")
            .env_remove("PTYRA_ACCOUNT")
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    )
}

const TIMEOUT: Duration = Duration::from_secs(5);

fn assert_answers() {
    let deadline = Instant::now() + TIMEOUT;
    let mut socket = loop {
        if let Ok(socket) = UnixStream::connect(temp::dir().join("control")) {
            break socket;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    };
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    socket
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"pane.list\",\"params\":{}}\n")
        .unwrap();
    let line = BufReader::new(socket).lines().next().unwrap().unwrap();
    assert!(
        serde_json::from_str::<serde_json::Value>(&line)
            .unwrap()
            .get("result")
            .is_some(),
        "{line}"
    );
}

#[test]
fn serve_refuses_a_live_socket() {
    let _first = start();
    assert_answers();
    let secret = temp::dir().join("state/view.secret");
    let original = std::fs::read(&secret).unwrap();
    let mut second = start();
    let deadline = Instant::now() + TIMEOUT;
    while second.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "second server stayed alive");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(second.0.wait().unwrap().code(), Some(1));
    let mut error = String::new();
    second
        .0
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut error)
        .unwrap();
    assert_eq!(
        error,
        format!(
            "ptyra: a server is already running at {}\n",
            temp::dir().join("control").display()
        )
    );
    assert_eq!(std::fs::read(secret).unwrap(), original);
    assert_answers();
}

#[test]
fn serve_replaces_a_stale_socket() {
    // A child leaves the stale socket. Bound here, the listener could leak into a server
    // another test spawns at that moment (macOS sets close-on-exec after `socket()`), and
    // that live copy would accept this test's connection and then drop it.
    let stale = Command::new("perl")
        .args([
            "-MIO::Socket::UNIX",
            "-e",
            "IO::Socket::UNIX->new(Type => SOCK_STREAM(), Local => shift, Listen => 1) or die $!",
        ])
        .arg(temp::dir().join("control"))
        .status()
        .unwrap();
    assert!(stale.success());
    assert!(temp::dir().join("control").exists());
    let _server = start();
    assert_answers();
}

#[test]
fn racing_starts_leave_one_server() {
    let mut a = start();
    let mut b = start();
    thread::sleep(TIMEOUT);
    assert_ne!(
        a.0.try_wait().unwrap().is_none(),
        b.0.try_wait().unwrap().is_none()
    );
    assert_answers();
}

/// A stop signal must stop the server even when it lands on the thread that
/// reads the stop pipe. GNU `timeout` reliably hits that thread on macOS; the
/// test is skipped where it is not installed.
#[test]
fn timeout_stops_the_server() {
    let Some(timeout) = [
        "/opt/homebrew/bin/timeout",
        "/usr/local/bin/timeout",
        "/usr/bin/timeout",
    ]
    .into_iter()
    .find(|p| std::path::Path::new(p).exists()) else {
        eprintln!("skipped: no GNU timeout");
        return;
    };
    for _ in 0..3 {
        let dir = temp::dir();
        let mut run = Server(
            Command::new(timeout)
                .args(["-k", "8", "2"])
                .arg(env!("CARGO_BIN_EXE_ptyra"))
                .arg("serve")
                .env("PTYRA_SOCKET", dir.join("control"))
                .env("PTYRA_STATE", &dir)
                .env("PTYRA_GRID_DIR", &dir)
                .env("SHELL", "/bin/bash")
                .env("PTYRA_SKIP_USER_RC", "1")
                .spawn()
                .unwrap(),
        );
        until(20, || run.0.try_wait().unwrap().is_some());
        // 124: the server stopped on SIGTERM. 137 would mean it needed SIGKILL.
        assert_eq!(run.0.wait().unwrap().code(), Some(124));
    }
}
