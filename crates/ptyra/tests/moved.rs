use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn moved_methods_are_unavailable_without_their_extension() {
    let dir = temp::dir();
    let state = dir.join("state");
    fs::create_dir_all(&state).unwrap();
    let socket = dir.join("ptyra.sock");
    let mut server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("SHELL", "/bin/sh")
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", &dir)
        .env("PTYRA_SOCKET", &socket)
        .env("PTYRA_STATE", &state)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_until(|| socket.exists(), "socket");
    for method in ["task.list", "subagent.list", "telemetry.opt"] {
        let reply = rpc(socket.to_str().unwrap(), method);
        assert!(reply.contains("Unavailable"), "{method} {reply}");
    }
    let window = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("window")
        .env("PTYRA_STATE", &state)
        .env("PTYRA_SOCKET", &socket)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&window.stderr);
    assert!(err.contains("window extension is not installed"), "{err}");
    let _ = server.kill();
    let _ = server.wait();
}

#[test]
fn workspace_runs_every_extension_test() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for name in [
        "hello",
        "github",
        "telegram",
        "slack",
        "browser",
        "tasks",
        "subagents",
        "telemetry",
        "window",
    ] {
        let dir = root.join("extensions").join(name);
        let extension = ptyra::extensions::read_manifest(&dir).unwrap();
        if !extension.platforms.contains(&ptyra::extensions::platform()) {
            continue;
        }
        let manifest = dir.join("Cargo.toml");
        let status = Command::new("cargo")
            .args(["test", "--locked", "--manifest-path"])
            .arg(&manifest)
            .env("PTYRA_TEST_SERVER", env!("CARGO_BIN_EXE_ptyra"))
            .args(["--", "--test-threads=1"])
            .status()
            .unwrap();
        assert!(status.success(), "{name}");
    }
}

fn rpc(socket: &str, method: &str) -> String {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    writeln!(
        stream,
        r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{{}}}}"#
    )
    .unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if ready() {
            return;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    panic!("{message}");
}

#[path = "support/temp.rs"]
mod temp;
