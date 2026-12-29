use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, CommandBuilder, PtySize};

#[test]
fn the_attached_client_shows_the_tree_history_scroll_search_and_asks() {
    let dir = scratch("native");
    let socket = format!(
        "{}/ptyra-m18-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        "#!/bin/sh\n\
         printf 'find-me\\n'\n\
         printf '\\033]133;A\\007'\n\
         read cmd\n\
         printf '\\033]133;B\\007\\033]133;C\\007\\033]133;D;0\\007'\n\
         printf '\\033[?1049h'\n\
         printf 'only-alt\\n'\n\
         printf '\\033[?1049l'\n\
         printf '\\033]999;raw-only\\007'\n\
         i=0\n\
         while [ \"$i\" -lt 30 ]; do\n\
           printf 'pad-%s\\n' \"$i\"\n\
           i=$((i+1))\n\
         done\n\
         read line\n\
         printf '%s\\n' \"$line\"\n\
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

    let listed = rpc(&socket, 1, "pane.list", "{}");
    let primary = first_id(&listed);
    wait_until(
        || {
            let frame = rpc(&socket, 2, "view.frame", "{}");
            frame.contains("find-me") && frame.contains("\"status\":\"edit\"")
        },
        "prompt",
    );

    let first = rpc(&socket, 3, "view.attach", &attach::params(&socket, "{}"));
    let client = field(&first, "id");
    assert!(first.contains("\"focused\":true"), "{first}");
    let second = rpc(&socket, 4, "view.attach", &attach::params(&socket, "{}"));
    let other = field(&second, "id");
    assert_ne!(client, other, "{second}");
    assert!(second.contains("\"focused\":false"), "{second}");

    let mut occupant = UnixStream::connect(&socket).expect("occupant");
    occupant
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("timeout");
    writeln!(
        occupant,
        r#"{{"jsonrpc":"2.0","id":5,"method":"occupant.start","params":{{"name":"codex","command":"sleep 30"}}}}"#
    )
    .expect("start");
    occupant.flush().expect("flush");
    let _hold = occupant;

    let seen = wait_value(
        || rpc(&socket, 6, "view.frame", &client_params(&client)),
        "unknown",
    );
    assert!(seen.contains(&format!("\"id\":\"{primary}\"")), "{seen}");
    assert!(seen.contains("\"name\":\"codex\""), "{seen}");
    assert!(seen.contains("\"state\":\"unknown\""), "{seen}");
    assert!(
        !seen.contains("\"state\":\"idle\""),
        "unknown is labeled unknown: {seen}"
    );
    assert!(seen.contains("\"history\""), "{seen}");

    rpc(
        &socket,
        7,
        "view.scroll",
        &format!(r#"{{"client":"{client}","offset":4}}"#),
    );
    let mine = rpc(&socket, 8, "view.frame", &client_params(&client));
    let theirs = rpc(&socket, 9, "view.frame", &client_params(&other));
    assert!(mine.contains("\"scroll\":4"), "{mine}");
    assert!(theirs.contains("\"scroll\":0"), "{theirs}");

    let selected = rpc(
        &socket,
        10,
        "view.select",
        &format!(r#"{{"client":"{client}","text":"picked"}}"#),
    );
    assert!(!selected.contains("\"clipboard\":\"picked\""), "{selected}");
    let after_select = rpc(&socket, 11, "view.frame", &client_params(&client));
    assert!(
        after_select.contains("\"clipboard\":null"),
        "copy is explicit: {after_select}"
    );
    assert!(
        after_select.contains("\"selection\":\"picked\""),
        "{after_select}"
    );
    let other_selection = rpc(&socket, 12, "view.frame", &client_params(&other));
    assert!(
        other_selection.contains("\"selection\":null"),
        "{other_selection}"
    );
    rpc(
        &socket,
        13,
        "view.copy",
        &format!(r#"{{"client":"{client}"}}"#),
    );
    let copied = rpc(&socket, 14, "view.frame", &client_params(&client));
    assert!(copied.contains("\"clipboard\":\"picked\""), "{copied}");
    let other_clip = rpc(&socket, 15, "view.frame", &client_params(&other));
    assert!(other_clip.contains("\"clipboard\":null"), "{other_clip}");

    rpc(
        &socket,
        16,
        "view.input",
        &view::params(&first, r#"{"keys":"make"}"#),
    );
    rpc(
        &socket,
        17,
        "view.input",
        &view::params(&first, r#"{"keys":"\n"}"#),
    );
    let history = wait_value(
        || rpc(&socket, 18, "view.frame", &client_params(&client)),
        "pad-29",
    );
    assert!(history.contains("make"), "{history}");

    let found = rpc(
        &socket,
        19,
        "view.search",
        &format!(r#"{{"client":"{client}","query":"find-me"}}"#),
    );
    assert!(found.contains("\"source\":\"scrollback\""), "{found}");
    let alt = rpc(
        &socket,
        20,
        "view.search",
        &format!(r#"{{"client":"{client}","query":"only-alt"}}"#),
    );
    assert!(alt.contains("\"hits\":[]"), "{alt}");
    let raw = rpc(
        &socket,
        21,
        "view.search",
        &format!(r#"{{"client":"{client}","query":"raw-only"}}"#),
    );
    assert!(raw.contains("\"hits\":[]"), "{raw}");
    let block = rpc(
        &socket,
        22,
        "view.search",
        &format!(r#"{{"client":"{client}","query":"make"}}"#),
    );
    assert!(block.contains("\"source\":\"block\""), "{block}");
    let still = rpc(&socket, 23, "view.frame", &client_params(&client));
    assert!(still.contains("\"scroll\":4"), "{still}");
    let other_still = rpc(&socket, 24, "view.frame", &client_params(&other));
    assert!(other_still.contains("\"scroll\":0"), "{other_still}");

    rpc(
        &socket,
        25,
        "view.input",
        &view::params(&first, r#"{"keys":"\u001b]52;c;aGVsbG8=\u0007\n"}"#),
    );
    let osc = wait_value(
        || rpc(&socket, 26, "view.frame", &client_params(&client)),
        "\"clipboard\":\"hello\"",
    );
    assert!(osc.contains("\"clipboard\":\"hello\""), "{osc}");
    let hidden = rpc(&socket, 27, "view.frame", &client_params(&other));
    assert!(
        hidden.contains("\"clipboard\":null"),
        "osc 52 stays on the focused client: {hidden}"
    );

    let opened = rpc(
        &socket,
        28,
        "ask.open",
        r#"{"prompt":"ship?","occupant":"codex"}"#,
    );
    assert!(opened.contains("ship?"), "{opened}");
    let listed = rpc(&socket, 29, "view.frame", &client_params(&client));
    assert!(listed.contains("\"prompt\":\"ship?\""), "{listed}");
    rpc(
        &socket,
        30,
        "view.input",
        &view::params(&first, r#"{"keys":"yes"}"#),
    );
    rpc(
        &socket,
        31,
        "view.select",
        &format!(r#"{{"client":"{client}","text":"yes"}}"#),
    );
    let untouched = rpc(&socket, 32, "view.frame", &client_params(&client));
    assert!(
        untouched.contains("\"prompt\":\"ship?\""),
        "a grid key does not answer: {untouched}"
    );
    let draw = attach_screen(&socket);
    assert!(draw.contains("codex"), "{draw}");
    assert!(draw.contains("ship?"), "{draw}");
    assert!(draw.contains("make"), "{draw}");

    let answered = rpc(
        &socket,
        33,
        "view.answer",
        &view::params(&first, r#"{"id":"1","choice":"yes"}"#),
    );
    assert!(answered.contains("answered"), "{answered}");
    let cleared = rpc(&socket, 34, "view.frame", &client_params(&client));
    assert!(cleared.contains("\"asks\":[]"), "{cleared}");
}

fn attach_screen(socket: &str) -> String {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 24,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("pty");
    let mut cmd = CommandBuilder::new(env!("CARGO_BIN_EXE_ptyra"));
    cmd.arg("attach");
    cmd.env("PTYRA_GRID_DIR", temp::dir());
    cmd.env("PTYRA_SOCKET", socket);
    let mut child = pair.slave.spawn_command(cmd).expect("attach");
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    let mut captured = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        while let Ok(bytes) = rx.try_recv() {
            captured.extend(bytes);
        }
        let text = String::from_utf8_lossy(&captured);
        if text.contains("codex") && text.contains("ship?") && text.contains("make") {
            let _ = child.kill();
            return text.to_string();
        }
        thread::sleep(Duration::from_millis(30));
    }
    let _ = child.kill();
    String::from_utf8_lossy(&captured).to_string()
}

fn client_params(client: &str) -> String {
    format!(r#"{{"client":"{client}"}}"#)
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
    last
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

fn first_id(text: &str) -> String {
    field(text, "id")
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
    let dir = temp::dir().join(format!("ptyra-m18-{name}-{}", std::process::id()));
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
        thread::sleep(Duration::from_millis(40));
        let _ = Command::new("kill")
            .args(["-9", &self.0.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.0.wait();
    }
}

#[path = "support/view.rs"]
mod view;

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;
