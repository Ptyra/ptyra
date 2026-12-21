use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn telemetry_stays_off_until_the_account_opts_in_and_skips_pane_text() {
    let dir = scratch("telemetry");
    let state = dir.join("state");
    fs::create_dir_all(&state).expect("state");
    let commands = dir.join("commands");
    let socket = format!(
        "{}/ptyra-m24-{}.sock",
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
             while read cmd; do\n\
             printf '%s\\n' \"$cmd\" >> '{}'\n\
             printf 'secret-output\\n'\n\
             printf '\\033]133;B\\007\\033]133;C\\007\\033]133;D;0\\007'\n\
             printf '\\033]133;A\\007'\n\
             done\n",
            commands.display(),
        ),
    )
    .expect("shell");
    let mut perms = fs::metadata(&shell).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");

    let server = Command::new(ext::ptyra_bin())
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
    let _keep = Reap(server);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket");
    ext::install(&socket, "telemetry", env!("CARGO_BIN_EXE_telemetry"));

    let mut session = open_session(&socket, "ada");
    wait_until(
        || {
            session
                .call(1, "view.frame", "{}")
                .contains("\"status\":\"edit")
        },
        "prompt",
    );
    let first = session.call(2, "block.run", r#"{"command":"secret-cmd"}"#);
    assert!(first.contains("secret-cmd"), "{first}");
    wait_until(
        || {
            fs::read_to_string(&commands)
                .unwrap_or_default()
                .contains("secret-cmd")
        },
        "secret command",
    );
    session.call(3, "input.release", "{}");
    let ask = session.call(4, "ask.open", r#"{"prompt":"secret-ask?"}"#);
    assert!(ask.contains("secret-ask?"), "{ask}");
    let quiet = export(&state);
    assert!(quiet.is_empty(), "{quiet}");

    let opted = session.call(5, "telemetry.opt", r#"{"in":true}"#);
    assert!(opted.contains("\"in\":true"), "{opted}");
    let attached = session.call(20, "view.attach", &attach::params(&socket, "{}"));
    session.call(
        6,
        "view.answer",
        &view::params(&attached, r#"{"id":"1","choice":"yes"}"#),
    );
    let second = session.call(7, "block.run", r#"{"command":"hidden-cmd"}"#);
    assert!(second.contains("hidden-cmd"), "{second}");
    wait_until(
        || {
            fs::read_to_string(&commands)
                .unwrap_or_default()
                .contains("hidden-cmd")
        },
        "hidden command",
    );
    session.call(8, "input.release", "{}");
    let hidden = session.call(9, "ask.open", r#"{"prompt":"hidden-ask?"}"#);
    assert!(hidden.contains("hidden-ask?"), "{hidden}");
    wait_until(
        || {
            let text = export(&state);
            text.contains("{\"kind\":\"submit\"}") && text.contains("{\"kind\":\"ask\"}")
        },
        "telemetry lines",
    );
    let shown = export(&state);
    assert_eq!(shown.lines().count(), 2, "{shown}");
    assert!(shown.contains("{\"kind\":\"submit\"}"), "{shown}");
    assert!(shown.contains("{\"kind\":\"ask\"}"), "{shown}");
    for line in shown.lines() {
        assert!(
            line == "{\"kind\":\"submit\"}" || line == "{\"kind\":\"ask\"}",
            "{line}"
        );
    }
    assert!(!shown.contains("secret-cmd"), "{shown}");
    assert!(!shown.contains("secret-ask"), "{shown}");
    assert!(!shown.contains("secret-output"), "{shown}");
    assert!(!shown.contains("hidden-cmd"), "{shown}");
    assert!(!shown.contains("hidden-ask"), "{shown}");

    let out = session.call(10, "telemetry.opt", r#"{"in":false}"#);
    assert!(out.contains("\"in\":false"), "{out}");
    session.call(
        11,
        "view.answer",
        &view::params(&attached, r#"{"id":"2","choice":"no"}"#),
    );
    let later = session.call(12, "block.run", r#"{"command":"after-out"}"#);
    assert!(later.contains("after-out"), "{later}");
    wait_until(
        || {
            fs::read_to_string(&commands)
                .unwrap_or_default()
                .contains("after-out")
        },
        "after opt out",
    );
    assert_eq!(export(&state), shown);
}

fn export(state: &std::path::Path) -> String {
    fs::read_to_string(state.join("telemetry.jsonl")).unwrap_or_default()
}

fn open_session(socket: &str, account: &str) -> Session {
    let mut stream = UnixStream::connect(socket).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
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
    let dir = temp::dir().join(format!("ptyra-m24-{name}-{}", std::process::id()));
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

#[path = "../../../crates/ptyra/tests/support/attach.rs"]
mod attach;

#[path = "../../../crates/ptyra/tests/support/view.rs"]
mod view;

#[path = "../../../crates/ptyra/tests/support/temp.rs"]
mod temp;

#[path = "../../test-support/ext.rs"]
mod ext;

#[test]
fn keeps_original_consent_and_log_only_with_an_account() {
    for account in [false, true] {
        let state = scratch("legacy");
        let socket = state.join("s").to_str().unwrap().to_owned();
        fs::write(state.join("telemetry"), "in").unwrap();
        let old = "{\"kind\":\"submit\"}\n";
        fs::write(state.join("telemetry.jsonl"), old).unwrap();
        let mut cmd = Command::new(ext::ptyra_bin());
        cmd.arg("serve")
            .env("SHELL", "/bin/sh")
            .env("PTYRA_GRID_DIR", temp::dir())
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", &state)
            .env_remove("PTYRA_ACCOUNT");
        if account {
            cmd.env("PTYRA_ACCOUNT", "ada");
        }
        let _server = Reap(cmd.spawn().unwrap());
        wait_until(|| std::path::Path::new(&socket).exists(), "socket");
        ext::install(&socket, "telemetry", env!("CARGO_BIN_EXE_telemetry"));
        if account {
            let mut session = open_session(&socket, "ada");
            assert!(session
                .call(1, "ask.open", r#"{"prompt":"legacy?"}"#)
                .contains("legacy?"));
            wait_until(
                || export(&state) == format!("{old}{{\"kind\":\"ask\"}}\n"),
                "append ask",
            );
        } else {
            assert!(
                ext::rpc_account(&socket, "telemetry.opt", r#"{"in":true}"#, None)
                    .contains("Rejected")
            );
            assert_eq!(export(&state), old);
        }
    }
}
