use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn an_account_is_required_to_attach_and_is_the_principal() {
    let dir = scratch("account");
    let state = dir.join("state");
    fs::create_dir_all(&state).expect("state");
    let commands = dir.join("commands");
    let socket = format!(
        "{}/ptyra-m23-{}.sock",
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
             sleep 60\n",
            commands.display(),
        ),
    )
    .expect("shell");
    let mut perms = fs::metadata(&shell).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");

    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("SHELL", &shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &socket)
        .env("PTYRA_STATE", &state)
        .env("PTYRA_ACCOUNT", "ada")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve");
    let pid = server.id();
    let mut keep = Reap(server);
    let grid = format!("{}/ptyra-{pid}.grid.sock", temp::dir().display());
    // macOS can spend more than five seconds launching a freshly linked binary.
    wait_for(
        Duration::from_secs(180),
        || {
            if let Some(status) = keep.0.try_wait().expect("server status") {
                panic!("server exited before listening: {status}");
            }
            std::path::Path::new(&socket).exists()
        },
        "socket",
    );
    wait_until(|| std::path::Path::new(&grid).exists(), "grid socket");

    let stored = fs::read_to_string(state.join("account")).unwrap_or_default();
    assert_eq!(stored.trim(), "ada", "{stored}");
    assert_eq!(mode(&socket), 0o600, "control socket");
    assert_eq!(mode(&grid), 0o600, "grid socket");

    let sneaked = call_line(
        &socket,
        r#"{"jsonrpc":"2.0","id":1,"method":"block.run","params":{"command":"sneak"}}"#,
    );
    assert!(sneaked.contains("Rejected"), "{sneaked}");
    let missing = grid_hello(&grid, r#"{"proto":1,"caps":[]}"#);
    assert!(missing.contains("Rejected"), "{missing}");
    let wrong = grid_hello(&grid, r#"{"proto":1,"caps":[],"principal":"nope"}"#);
    assert!(wrong.contains("Rejected"), "{wrong}");
    let welcomed = grid_hello(&grid, r#"{"proto":1,"caps":[],"principal":"ada"}"#);
    assert!(welcomed.contains("\"proto\":1"), "{welcomed}");
    assert!(welcomed.contains("\"connection_id\""), "{welcomed}");

    let mut session = open_session(&socket, "ada");
    wait_until(
        || {
            session
                .call(2, "view.frame", "{}")
                .contains("\"status\":\"edit")
        },
        "prompt",
    );
    let ran = session.call(3, "block.run", r#"{"command":"keepme"}"#);
    assert!(ran.contains("keepme"), "{ran}");
    let listed = session.call(4, "block.list", "{}");
    assert!(listed.contains("\"principal\":\"ada\""), "{listed}");
    wait_until(
        || {
            fs::read_to_string(&commands)
                .unwrap_or_default()
                .contains("keepme")
        },
        "keepme written",
    );
    let typed = fs::read_to_string(&commands).unwrap_or_default();
    assert!(typed.contains("keepme"), "{typed}");
    assert!(!typed.contains("sneak"), "{typed}");
    assert_eq!(mode(&socket), 0o600, "control socket after attach");
    assert_eq!(mode(&grid), 0o600, "grid socket after attach");
    assert!(
        !std::path::Path::new(&format!("/tmp/ptyra-{pid}.account.sock")).exists(),
        "the account is a label on the existing sockets"
    );
}

fn open_session(socket: &str, account: &str) -> Session {
    let mut stream = UnixStream::connect(socket).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("timeout");
    writeln!(stream, r#"{{"account":"{account}"}}"#).expect("attach");
    stream.flush().expect("flush");
    let line = read_line(&mut stream);
    assert!(
        line.contains(&format!("\"account\":\"{account}\"")),
        "{line}"
    );
    Session { stream }
}

struct Session {
    stream: UnixStream,
}

impl Session {
    fn call(&mut self, id: u64, method: &str, params: &str) -> String {
        writeln!(
            self.stream,
            r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#
        )
        .expect("write");
        self.stream.flush().expect("flush");
        read_line(&mut self.stream)
    }
}

fn call_line(socket: &str, line: &str) -> String {
    let mut stream = UnixStream::connect(socket).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("timeout");
    writeln!(stream, "{line}").expect("write");
    stream.flush().expect("flush");
    read_line(&mut stream)
}

fn grid_hello(socket: &str, hello: &str) -> String {
    let mut stream = UnixStream::connect(socket).expect("grid");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("timeout");
    writeln!(stream, "{hello}").expect("hello");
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

fn mode(path: &str) -> u32 {
    fs::metadata(path).expect(path).mode() & 0o777
}

fn wait_until(ready: impl FnMut() -> bool, message: &str) {
    wait_for(Duration::from_secs(60), ready, message)
}

fn wait_for(timeout: Duration, mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(30));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m23-{name}-{}", std::process::id()));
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

#[path = "support/temp.rs"]
mod temp;
