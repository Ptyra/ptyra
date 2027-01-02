use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn call(stream: &UnixStream, method: &str) -> String {
    let mut stream = stream;
    let _ = writeln!(
        stream,
        r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{{}}}}"#
    );
    let mut line = String::new();
    let _ = BufReader::new(stream).read_line(&mut line);
    line
}

/// macOS starts an app with room for 256 open files, which about 25 panes use up.
#[test]
fn the_server_makes_room_for_more_open_files() {
    let dir = temp::dir();
    let socket = dir.join("ptyra.sock");
    let mut server = Server(
        Command::new("/bin/sh")
            .args(["-c", "ulimit -Sn 64; exec \"$0\" serve"])
            .arg(env!("CARGO_BIN_EXE_ptyra"))
            .env("HOME", &dir)
            .env("SHELL", "/bin/sh")
            .env("PTYRA_SKIP_USER_RC", "1")
            .env("PTYRA_GRID_DIR", &dir)
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", dir.join("state"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    while UnixStream::connect(&socket).is_err() {
        assert!(start.elapsed() < Duration::from_secs(60), "socket");
        std::thread::sleep(Duration::from_millis(30));
    }
    let mut views = Vec::new();
    for n in 0..60 {
        let view = UnixStream::connect(&socket).unwrap();
        view.set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let reply = call(&view, "pane.list");
        assert!(reply.contains("result"), "view {n}: {reply:?}");
        views.push(view);
    }
    for n in 0..5 {
        let reply = call(&views[0], "pane.create");
        assert!(reply.contains("\"id\":\""), "pane {n}: {reply:?}");
    }
    assert!(server.0.try_wait().unwrap().is_none(), "the server stopped");
}

#[path = "support/temp.rs"]
mod temp;
