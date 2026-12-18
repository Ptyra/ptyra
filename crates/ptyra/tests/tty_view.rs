use portable_pty::CommandBuilder;
use ptyra::PtyPane;
use std::{
    fs,
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

fn wait(pane: &PtyPane, ready: impl Fn(&str) -> bool) -> String {
    wait_for(pane, Duration::from_secs(5), ready)
}

fn wait_for(pane: &PtyPane, timeout: Duration, ready: impl Fn(&str) -> bool) -> String {
    let start = Instant::now();
    loop {
        let screen = pane.screen_text();
        if ready(&screen) {
            return screen;
        }
        assert!(start.elapsed() < timeout, "{screen}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Server(String);
impl Drop for Server {
    fn drop(&mut self) {
        if let Ok(pid) = fs::read_to_string(format!("{}/control.pid", self.0)) {
            unsafe {
                libc::kill(pid.trim().parse().unwrap(), libc::SIGTERM);
            }
        }
        for _ in 0..100 {
            if !std::path::Path::new(&format!("{}/control.pid", self.0)).exists() {
                let _ = fs::remove_dir_all(&self.0);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn start(name: &str) -> (Server, PtyPane, String) {
    let dir = format!("/tmp/ptyra-tty-{name}-{}", std::process::id());
    fs::create_dir(&dir).unwrap();
    let socket = format!("{dir}/control");
    let mut cmd = CommandBuilder::new(env!("CARGO_BIN_EXE_ptyra"));
    cmd.env("PTYRA_SOCKET", &socket);
    cmd.env("PTYRA_STATE", &dir);
    cmd.env("PTYRA_SKIP_USER_RC", "1");
    cmd.env("SHELL", "/bin/zsh");
    cmd.cwd("/tmp");
    let _server = Server(dir.clone());
    let pane = PtyPane::start(14, 60, cmd).unwrap();
    wait_for(&pane, Duration::from_secs(30), |s| {
        s.lines().last().is_some_and(|r| r.starts_with("edit"))
    });
    (_server, pane, socket)
}

#[test]
fn terminal_input_and_chrome() {
    let (_server, mut pane, socket) = start("chrome");
    let dir = &_server.0;
    std::thread::sleep(Duration::from_secs(1));
    pane.write_all(b"echo hello\r");
    let before = wait(&pane, |s| {
        s.lines()
            .any(|r| r.starts_with("1  echo hello") && r.contains("exit 0") && r.contains("ms"))
    });
    let row = before
        .lines()
        .find(|r| r.starts_with("1  echo hello"))
        .unwrap();
    let ms = row
        .split_once("exit 0")
        .unwrap()
        .1
        .trim_start()
        .split_once("ms")
        .unwrap()
        .0
        .parse::<u64>()
        .unwrap();
    assert!(ms < 500, "{row}");
    let top = before.lines().next().unwrap().to_string();
    assert!(!top.is_empty());
    pane.write_all(format!("\x1b[200~echo first\ntouch {dir}/ran\n\x1b[201~").as_bytes());
    wait(&pane, |s| s.contains("touch "));
    let mut stream = UnixStream::connect(socket).unwrap();
    let ask = serde_json::json!({
        "jsonrpc":"2.0", "method":"ask.open", "id":1,
        "params":{"prompt":format!("Ship it? {}", "界".repeat(80))}
    });
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    writeln!(stream, "{ask}").unwrap();
    stream.read_exact(&mut [0]).unwrap();
    let after = wait(&pane, |s| {
        s.lines()
            .last()
            .is_some_and(|r| r.starts_with("ask Ship it?"))
    });
    assert_eq!(after.lines().next(), Some(top.as_str()));
    assert_eq!(after.matches("Ship it?").count(), 1);
    assert!(!std::path::Path::new(&format!("{dir}/ran")).exists());
    pane.hangup();
}
