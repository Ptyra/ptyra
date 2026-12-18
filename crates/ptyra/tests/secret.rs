use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// M31: bytes typed while the program has echo off reach the PTY and never reach disk.
#[test]
fn a_password_typed_with_echo_off_never_reaches_disk() {
    let dir = scratch("secret");
    let state = dir.join("state");
    let socket = format!(
        "{}/ptyra-m31-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        "#!/bin/sh\n\
         stty -echo\n\
         printf 'human-prompt\\n'\n\
         read first\n\
         printf 'first-len=%s\\n' \"${#first}\"\n\
         printf 'agent-prompt\\n'\n\
         read second\n\
         printf 'second-len=%s\\n' \"${#second}\"\n\
         stty echo\n\
         printf 'open-prompt\\n'\n\
         read third\n\
         printf 'third=%s\\n' \"$third\"\n\
         sleep 60\n",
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
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve");
    let _keep = Reap(server);
    wait_until(|| Path::new(&socket).exists(), "socket");
    let screen = |needle: &str| rpc(&socket, r#"{"target":"live"}"#, "pane.read").contains(needle);

    // A human types a password through the view.
    wait_until(|| screen("human-prompt"), "human prompt");
    let frame = || rpc(&socket, "{}", "view.frame");
    wait_until(
        || frame().contains("\"secret\":true"),
        "the frame shows echo off",
    );
    let attached = rpc(&socket, &attach::params(&socket, "{}"), "view.attach");
    rpc(
        &socket,
        &view::params(&attached, r#"{"keys":"human-SECRET-1\n"}"#),
        "view.input",
    );
    wait_until(|| screen("first-len=14"), "first secret delivered");

    // An agent holding the lease types one with pane.send_keys.
    wait_until(|| screen("agent-prompt"), "agent prompt");
    let mut agent = Conn::open(&socket);
    let acquired = agent.call("input.acquire", "{}");
    assert!(acquired.contains("result"), "{acquired}");
    let sent = agent.call("pane.send_keys", r#"{"keys":"agent-SECRET-2\n"}"#);
    assert!(sent.contains("result"), "{sent}");
    wait_until(|| screen("second-len=14"), "second secret delivered");
    agent.call("input.release", "{}");

    // With echo back on, input is logged as before.
    wait_until(|| screen("open-prompt"), "open prompt");
    rpc(
        &socket,
        &view::params(&attached, r#"{"keys":"plain-VISIBLE\n"}"#),
        "view.input",
    );
    wait_until(|| screen("third=plain-VISIBLE"), "visible line delivered");
    assert!(frame().contains("\"secret\":false"), "{}", frame());

    let on_disk = || read_tree(&state);
    wait_until(
        || contains(&on_disk(), b"plain-VISIBLE"),
        "visible input logged",
    );
    let all = on_disk();
    assert!(
        !contains(&all, b"human-SECRET-1"),
        "a typed password is on disk"
    );
    assert!(
        !contains(&all, b"agent-SECRET-2"),
        "a sent password is on disk"
    );
    let records = fs::read_to_string(state.join("records.jsonl")).unwrap_or_default();
    assert!(records.contains("\"redacted\""), "{records}");
}

/// One control connection, so a lease taken on it stays held for the next call.
struct Conn {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
    id: u64,
}

impl Conn {
    fn open(socket: &str) -> Self {
        let stream = UnixStream::connect(socket).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        let reader = BufReader::new(stream.try_clone().expect("clone"));
        Self {
            stream,
            reader,
            id: 0,
        }
    }

    fn call(&mut self, method: &str, params: &str) -> String {
        self.id += 1;
        writeln!(
            self.stream,
            r#"{{"jsonrpc":"2.0","id":{},"method":"{method}","params":{params}}}"#,
            self.id
        )
        .expect("write");
        let mut line = String::new();
        let _ = self.reader.read_line(&mut line);
        line
    }
}

fn rpc(socket: &str, params: &str, method: &str) -> String {
    Conn::open(socket).call(method, params)
}

fn read_tree(root: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(read_tree(&path));
        } else if let Ok(bytes) = fs::read(&path) {
            out.extend(bytes);
        }
    }
    out
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|window| window == needle)
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m31-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

struct Reap(std::process::Child);

impl Drop for Reap {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.0.id() as i32, libc::SIGTERM);
        }
        let _ = self.0.wait();
    }
}

#[path = "support/view.rs"]
mod view;

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;
