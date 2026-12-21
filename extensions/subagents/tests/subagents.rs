use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn an_occupant_registers_a_subagent_beside_the_pane() {
    let dir = scratch("subagents");
    let commands = dir.join("commands");
    let done = dir.join("done");
    let socket = format!(
        "{}/ptyra-m26-{}.sock",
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
             printf 'saw-input\\n'\n\
             sleep 60\n",
            commands.display(),
        ),
    )
    .expect("shell");
    let mut perms = fs::metadata(&shell).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");

    let server = Command::new(ext::ptyra_bin())
        .arg("serve")
        .env("PTYRA_STATE", temp::dir().join("state"))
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
    ext::install(&socket, "subagents", env!("CARGO_BIN_EXE_subagents"));
    wait_until(
        || rpc(&socket, 1, "view.frame", "{}").contains("\"status\":\"edit"),
        "prompt",
    );

    let command = format!("while [ ! -f {} ]; do sleep 0.05; done", done.display());
    let mut occupant = UnixStream::connect(&socket).expect("occupant");
    writeln!(
        occupant,
        r#"{{"jsonrpc":"2.0","id":2,"method":"occupant.start","params":{{"name":"codex","command":"{command}"}}}}"#
    )
    .expect("start");
    occupant.flush().expect("flush");
    let _hold = occupant;
    let _ = wait_value(|| rpc(&socket, 3, "occupant.list", "{}"), "codex");

    let registered = rpc(
        &socket,
        4,
        "subagent.register",
        r#"{"occupant":"codex","name":"reviewer"}"#,
    );
    assert!(registered.contains("reviewer"), "{registered}");
    assert!(registered.contains("unknown"), "{registered}");
    let listed = rpc(&socket, 5, "subagent.list", "{}");
    assert!(listed.contains("\"name\":\"reviewer\""), "{listed}");
    assert!(listed.contains("\"occupant\":\"codex\""), "{listed}");
    assert!(listed.contains("\"state\":\"unknown\""), "{listed}");
    assert!(!listed.contains("\"state\":\"idle\""), "{listed}");
    let typed = fs::read_to_string(&commands).unwrap_or_default();
    assert!(!typed.contains("reviewer"), "{typed}");
    let screen = rpc(&socket, 6, "pane.read", r#"{"target":"live"}"#);
    assert!(!screen.contains("reviewer"), "{screen}");
    assert!(!screen.contains("saw-input"), "{screen}");

    let reported = rpc(
        &socket,
        7,
        "subagent.report",
        r#"{"occupant":"codex","name":"reviewer","state":"working"}"#,
    );
    assert!(reported.contains("\"state\":\"working\""), "{reported}");
    let working = rpc(&socket, 8, "subagent.list", "{}");
    assert!(working.contains("\"state\":\"working\""), "{working}");
    assert!(working.contains("reviewer"), "{working}");

    fs::write(&done, "stop").expect("stop");
    wait_until(
        || !rpc(&socket, 9, "occupant.list", "{}").contains("codex"),
        "occupant exit",
    );
    let cleared = rpc(&socket, 10, "subagent.list", "{}");
    assert!(!cleared.contains("reviewer"), "{cleared}");
    assert!(cleared.contains("\"result\":[]"), "{cleared}");
}

fn rpc(socket: &str, id: u64, method: &str, params: &str) -> String {
    let mut stream = UnixStream::connect(socket).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("timeout");
    writeln!(
        stream,
        r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#
    )
    .expect("write");
    stream.flush().expect("flush");
    read_line(&mut stream)
}

fn read_line(stream: &mut UnixStream) -> String {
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

fn wait_value(mut probe: impl FnMut() -> String, needle: &str) -> String {
    let start = Instant::now();
    let mut last = String::new();
    while start.elapsed() < Duration::from_secs(5) {
        last = probe();
        if last.contains(needle) {
            return last;
        }
        thread::sleep(Duration::from_millis(30));
    }
    panic!("{needle} missing in {last}");
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(30));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m26-{name}-{}", std::process::id()));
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

#[path = "../../../crates/ptyra/tests/support/temp.rs"]
mod temp;

#[path = "../../test-support/ext.rs"]
mod ext;
