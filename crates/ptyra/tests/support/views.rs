mod temp;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    process::{Child, Command},
    time::{Duration, Instant},
};

pub struct Server(pub Child, pub std::path::PathBuf);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn until(seconds: u64, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(seconds));
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn setup() -> (
    Server,
    impl Fn(&str, Value) -> Value,
    Value,
    Value,
    [Value; 2],
) {
    let dir = temp::dir();
    let socket = dir.join("control");
    let server = Server(
        Command::new(env!("CARGO_BIN_EXE_ptyra"))
            .arg("serve")
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", &dir)
            .env("PTYRA_GRID_DIR", &dir)
            .env("SHELL", "/bin/bash")
            .env("PTYRA_SKIP_USER_RC", "1")
            .spawn()
            .unwrap(),
        dir.clone(),
    );
    let grid = dir.join(format!("ptyra-{}.grid.sock", server.0.id()));
    until(60, || {
        socket.exists() && grid.exists() && dir.join("view.secret").exists()
    });
    let call = move |method: &str, params: Value| {
        let mut stream = UnixStream::connect(&socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        writeln!(
            stream,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        let reply = serde_json::from_str::<Value>(&line).unwrap();
        if reply["error"].is_null() {
            reply["result"].clone()
        } else {
            reply["error"]["message"].clone()
        }
    };
    let first = call("pane.list", json!({}))[0]["id"].clone();
    let second = call("pane.create", json!({}))["id"].clone();
    let secret = std::fs::read_to_string(dir.join("view.secret")).unwrap();
    let attach = |appearance, focused: bool| {
        let v = call(
            "view.attach",
            json!({"secret":secret.trim(),"appearance":appearance}),
        );
        assert!(v["id"].is_string(), "{v}");
        assert_eq!(v["focused"], focused);
        json!({"client":v["id"],"token":v["token"]})
    };
    let a = attach("dark", true);
    let b = attach("light", false);
    (server, call, first, second, [a, b])
}
