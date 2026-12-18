#[path = "support/temp.rs"]
mod temp;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    process::{Child, Command},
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
    let events = call("events.subscribe", json!({"filter":"layout","since":since}));
    assert_eq!(
        events["events"][0]["body"],
        json!({"kind":"primary","pane":second})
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
