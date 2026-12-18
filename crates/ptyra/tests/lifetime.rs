#[path = "support/temp.rs"]
mod temp;

use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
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

fn start() -> Server {
    let root = temp::dir();
    Server(
        Command::new(env!("CARGO_BIN_EXE_ptyra"))
            .arg("serve")
            .env("PTYRA_SOCKET", root.join("control"))
            .env("PTYRA_STATE", root.join("state"))
            .env("PTYRA_GRID_DIR", root)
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
    drop(UnixListener::bind(temp::dir().join("control")).unwrap());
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
