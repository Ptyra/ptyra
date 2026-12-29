use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn a_subscribed_client_hears_asks_failures_and_unseen_done() {
    let dir = scratch("notices");
    let socket = format!(
        "{}/ptyra-m21-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        "#!/bin/sh\n\
         printf '\\033]133;A\\007'\n\
         read cmd\n\
         printf 'noise-line\\n'\n\
         printf '\\033]133;B\\007\\033]133;C\\007\\033]133;D;1\\007'\n\
         printf '\\033]133;A\\007'\n\
         sleep 60\n",
    )
    .expect("shell");
    let mut perms = fs::metadata(&shell).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");

    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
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
    wait_until(
        || rpc(&socket, 1, "view.frame", "{}").contains("\"status\":\"edit"),
        "prompt",
    );

    let alice = field(
        &rpc(&socket, 2, "view.attach", &attach::params(&socket, "{}")),
        "id",
    );
    let bob = field(
        &rpc(&socket, 3, "view.attach", &attach::params(&socket, "{}")),
        "id",
    );
    let failed = rpc(&socket, 4, "block.run", r#"{"command":"fail"}"#);
    assert!(failed.contains("fail"), "{failed}");
    let _ = wait_value(|| rpc(&socket, 5, "block.list", "{}"), "\"exit_code\":1");
    let _ = wait_value(
        || rpc(&socket, 6, "view.frame", &client(&alice)),
        "noise-line",
    );
    let alice_fail = notices_of(&rpc(&socket, 7, "view.frame", &client(&alice)));
    let bob_fail = notices_of(&rpc(&socket, 8, "view.frame", &client(&bob)));
    assert!(alice_fail.contains("\"kind\":\"failed\""), "{alice_fail}");
    assert!(bob_fail.contains("\"kind\":\"failed\""), "{bob_fail}");
    assert!(!alice_fail.contains("noise-line"), "{alice_fail}");
    assert!(!bob_fail.contains("noise-line"), "{bob_fail}");
    let alice_badge = rpc(&socket, 9, "view.frame", &client(&alice));
    let bob_badge = rpc(&socket, 10, "view.frame", &client(&bob));
    assert!(alice_badge.contains("\"failed\":true"), "{alice_badge}");
    assert!(bob_badge.contains("\"failed\":true"), "{bob_badge}");

    rpc(&socket, 11, "input.release", "{}");
    wait_until(
        || rpc(&socket, 12, "view.frame", "{}").contains("\"status\":\"edit"),
        "next prompt",
    );
    let mut occupant = UnixStream::connect(&socket).expect("occupant");
    writeln!(
        occupant,
        r#"{{"jsonrpc":"2.0","id":13,"method":"occupant.start","params":{{"name":"codex","command":"sleep 30"}}}}"#
    )
    .expect("start");
    occupant.flush().expect("flush");
    let _hold = occupant;
    let _ = wait_value(|| rpc(&socket, 14, "occupant.list", "{}"), "codex");
    let reported = rpc(
        &socket,
        15,
        "occupant.report_state",
        r#"{"name":"codex","state":"done"}"#,
    );
    assert!(reported.contains("done"), "{reported}");
    let opened = rpc(
        &socket,
        16,
        "ask.open",
        r#"{"prompt":"ship?","occupant":"codex"}"#,
    );
    assert!(opened.contains("ship?"), "{opened}");

    let alice_notes = notices_of(&rpc(&socket, 17, "view.frame", &client(&alice)));
    let bob_notes = notices_of(&rpc(&socket, 18, "view.frame", &client(&bob)));
    assert!(alice_notes.contains("\"kind\":\"ask\""), "{alice_notes}");
    assert!(alice_notes.contains("ship?"), "{alice_notes}");
    assert!(alice_notes.contains("\"kind\":\"done\""), "{alice_notes}");
    assert!(alice_notes.contains("codex"), "{alice_notes}");
    assert!(bob_notes.contains("ship?"), "{bob_notes}");
    assert!(bob_notes.contains("codex"), "{bob_notes}");
    assert!(!alice_notes.contains("noise-line"), "{alice_notes}");

    let looked = rpc(&socket, 19, "view.look", &client(&alice));
    assert!(looked.contains("\"seen\":true"), "{looked}");
    assert!(looked.contains("\"failed\":false"), "{looked}");
    let alice_after = rpc(&socket, 20, "view.frame", &client(&alice));
    let bob_after = rpc(&socket, 21, "view.frame", &client(&bob));
    let alice_left = notices_of(&alice_after);
    let bob_left = notices_of(&bob_after);
    assert!(!alice_left.contains("\"kind\":\"done\""), "{alice_left}");
    assert!(alice_after.contains("\"seen\":true"), "{alice_after}");
    assert!(alice_after.contains("\"failed\":false"), "{alice_after}");
    assert!(bob_left.contains("\"kind\":\"done\""), "{bob_left}");
    assert!(bob_after.contains("\"failed\":true"), "{bob_after}");

    let carol = field(
        &rpc(&socket, 22, "view.attach", &attach::params(&socket, "{}")),
        "id",
    );
    let joined = rpc(&socket, 23, "view.frame", &client(&carol));
    assert!(joined.contains("\"prompt\":\"ship?\""), "{joined}");
    assert!(joined.contains("codex"), "{joined}");
}

fn client(id: &str) -> String {
    format!(r#"{{"client":"{id}"}}"#)
}

fn notices_of(frame: &str) -> String {
    let key = "\"notices\":";
    let start = frame.find(key).unwrap_or_else(|| panic!("{frame}")) + key.len();
    let end = frame[start..]
        .find(']')
        .unwrap_or_else(|| panic!("{frame}"))
        + start
        + 1;
    frame[start..end].to_string()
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

fn field(text: &str, key: &str) -> String {
    let pattern = format!("\"{key}\":\"");
    let start = text.find(&pattern).unwrap_or_else(|| panic!("{text}")) + pattern.len();
    let end = text[start..].find('"').expect("end") + start;
    text[start..end].to_string()
}

fn wait_value(mut probe: impl FnMut() -> String, needle: &str) -> String {
    let start = Instant::now();
    let mut last = String::new();
    while start.elapsed() < Duration::from_secs(60) {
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
    while start.elapsed() < Duration::from_secs(60) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(30));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m21-{name}-{}", std::process::id()));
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

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;
