//! M28: an approval client writes the declared keys of its choice into the pane that owns the ask.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ptyra::Bus;

const CHOICES: &str = r#"[{"label":"Allow","keys":"y\n"},{"label":"Deny","keys":"n\n"}]"#;

fn call(live: &mut Bus, method: &str, params: &str) -> (String, Vec<u8>) {
    let request = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{params}}}"#);
    live.call(&request, false, false)
}

fn open_with(live: &mut Bus, choices: &str) -> (String, Vec<u8>) {
    call(
        live,
        "ask.open",
        &format!(r#"{{"prompt":"Allow rm?","choices":{choices}}}"#),
    )
}

#[test]
fn a_declared_choice_writes_its_keys_once() {
    let mut live = Bus::open();
    let (opened, bytes) = open_with(&mut live, CHOICES);
    assert!(bytes.is_empty(), "opening an ask writes nothing");
    assert!(opened.contains("\"state\":\"open\""), "{opened}");

    let (answered, bytes) = human::answer(&mut live, r#"{"id":"1","choice":"Allow"}"#);
    assert_eq!(bytes, b"y\n", "{answered}");
    assert!(answered.contains("\"state\":\"answered\""), "{answered}");
    assert!(answered.contains("\"choice\":\"Allow\""), "{answered}");

    let (again, bytes) = human::answer(&mut live, r#"{"id":"1","choice":"Deny"}"#);
    assert!(again.contains("Rejected"), "{again}");
    assert!(bytes.is_empty(), "a second answer writes nothing");
}

#[test]
fn an_undeclared_label_is_rejected_and_the_ask_stays_open() {
    let mut live = Bus::open();
    open_with(&mut live, CHOICES);
    let (wrong, bytes) = human::answer(&mut live, r#"{"id":"1","choice":"y"}"#);
    assert!(wrong.contains("Rejected"), "{wrong}");
    assert!(bytes.is_empty());
    let (listed, _) = call(&mut live, "ask.list", "{}");
    assert!(listed.contains("\"state\":\"open\""), "{listed}");

    let (unknown, bytes) = human::answer(&mut live, r#"{"id":"9","choice":"Allow"}"#);
    assert!(unknown.contains("Rejected"), "{unknown}");
    assert!(bytes.is_empty());
}

#[test]
fn malformed_choices_are_rejected_and_open_no_ask() {
    let long = "x".repeat(4097);
    let bad = [
        r#"[{"label":"","keys":"y"}]"#.to_string(),
        r#"[{"label":"Allow","keys":""}]"#.to_string(),
        r#"[{"label":"Allow","keys":"y"},{"label":"Allow","keys":"n"}]"#.to_string(),
        r#"[{"label":"Allow"}]"#.to_string(),
        r#""Allow""#.to_string(),
        r#"[]"#.to_string(),
        format!(r#"[{{"label":"Allow","keys":"{long}"}}]"#),
    ];
    let mut live = Bus::open();
    for choices in &bad {
        let (opened, bytes) = open_with(&mut live, choices);
        assert!(opened.contains("Rejected"), "{choices}: {opened}");
        assert!(bytes.is_empty());
    }
    let (listed, _) = call(&mut live, "ask.list", "{}");
    assert!(!listed.contains("Allow rm?"), "{listed}");
}

#[test]
fn an_ask_without_choices_writes_nothing() {
    let mut live = Bus::open();
    call(&mut live, "ask.open", r#"{"prompt":"Ship it?"}"#);
    let (answered, bytes) = human::answer(&mut live, r#"{"id":"1","choice":"yes"}"#);
    assert!(answered.contains("\"state\":\"answered\""), "{answered}");
    assert!(bytes.is_empty());
}

#[test]
fn the_list_shows_labels_and_not_keys() {
    let mut live = Bus::open();
    open_with(
        &mut live,
        r#"[{"label":"Allow","keys":"secret-keys-1\n"},{"label":"Deny","keys":"n\n"}]"#,
    );
    let (listed, _) = call(&mut live, "ask.list", "{}");
    assert!(
        listed.contains("\"choices\":[\"Allow\",\"Deny\"]"),
        "{listed}"
    );
    assert!(!listed.contains("secret-keys-1"), "{listed}");
}

#[test]
fn the_grid_and_send_keys_still_cannot_answer() {
    let mut live = Bus::open();
    let pane = live.primary().to_owned();
    live.feed(&pane, b"\x1b]133;A\x07\x1b]133;B\x07");
    open_with(&mut live, CHOICES);
    assert_eq!(live.handle_key("y", false, false), b"");
    assert_eq!(live.handle_key("\r", false, false), b"");
    call(&mut live, "input.acquire", "{}");
    let (busy, bytes) = call(&mut live, "pane.send_keys", r#"{"keys":"y\n"}"#);
    assert!(busy.contains("Busy"), "{busy}");
    assert!(bytes.is_empty());
    let (listed, _) = call(&mut live, "ask.list", "{}");
    assert!(listed.contains("\"state\":\"open\""), "{listed}");
}

#[test]
fn the_program_in_the_asking_pane_reads_the_choice() {
    let dir = scratch("e2e");
    let state = dir.join("state");
    let socket = format!(
        "{}/ptyra-m28-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        "#!/bin/sh\n\
         printf 'approve-%s?\\n' \"$PTYRA_PANE_ID\"\n\
         read answer\n\
         printf 'got=[%s]\\n' \"$answer\"\n\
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
    // macOS can delay the first launch of a freshly linked server.
    wait_for(
        Duration::from_secs(60),
        || Path::new(&socket).exists(),
        "socket",
    );

    let primary = field(&rpc(&socket, "pane.list", "{}"), "id");
    let other = field(&rpc(&socket, "pane.create", "{}"), "id");
    let screen = |pane: &str| {
        rpc(
            &socket,
            "pane.read",
            &format!(r#"{{"target":"live","pane":"{pane}"}}"#),
        )
    };
    wait_until(|| screen(&primary).contains("approve-"), "primary prompt");
    wait_until(|| screen(&other).contains("approve-"), "other prompt");

    let opened = rpc(
        &socket,
        "ask.open",
        &format!(
            r#"{{"pane":"{primary}","prompt":"Allow rm?","choices":[{{"label":"Allow","keys":"approve-7Q\n"}},{{"label":"Deny","keys":"n\n"}}]}}"#
        ),
    );
    let ask = field(&opened, "id");

    let frame = rpc(&socket, "view.frame", "{}");
    assert!(
        frame.contains("\"choices\":[\"Allow\",\"Deny\"]"),
        "{frame}"
    );
    assert!(!frame.contains("approve-7Q"), "{frame}");

    // The human answers from the view, without focusing the pane.
    let attached = rpc(&socket, "view.attach", &attach::params(&socket, "{}"));
    let answered = rpc(
        &socket,
        "view.answer",
        &view::params(&attached, &format!(r#"{{"id":"{ask}","choice":"Allow"}}"#)),
    );
    assert!(answered.contains("\"state\":\"answered\""), "{answered}");
    wait_until(
        || screen(&primary).contains("got=[approve-7Q]"),
        "the program read the choice",
    );
    thread::sleep(Duration::from_millis(300));
    assert!(
        !screen(&other).contains("got="),
        "another pane received the keys"
    );

    let again = rpc(
        &socket,
        "view.answer",
        &view::params(&attached, &format!(r#"{{"id":"{ask}","choice":"Deny"}}"#)),
    );
    assert!(again.contains("Rejected"), "{again}");

    wait_until(
        || contains(&read_tree(&state), b"approve-7Q"),
        "pty_in holds the keys",
    );

    // A closed pane's ask is cancelled and cannot be answered.
    let opened = rpc(
        &socket,
        "ask.open",
        &format!(r#"{{"pane":"{other}","prompt":"Close?","choices":{CHOICES}}}"#),
    );
    let closing = field(&opened, "id");
    rpc(&socket, "pane.close", &format!(r#"{{"pane":"{other}"}}"#));
    let late = rpc(
        &socket,
        "view.answer",
        &view::params(
            &attached,
            &format!(r#"{{"id":"{closing}","choice":"Allow"}}"#),
        ),
    );
    assert!(
        late.contains("Rejected") || late.contains("UnknownPane"),
        "{late}"
    );
}

fn rpc(socket: &str, method: &str, params: &str) -> String {
    let stream = UnixStream::connect(socket).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let mut writer = stream.try_clone().expect("clone");
    writeln!(
        writer,
        r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{params}}}"#
    )
    .expect("write");
    let mut line = String::new();
    let _ = BufReader::new(stream).read_line(&mut line);
    line
}

fn field(text: &str, key: &str) -> String {
    let pattern = format!("\"{key}\":\"");
    let start = text.find(&pattern).unwrap_or_else(|| panic!("{text}")) + pattern.len();
    let end = text[start..].find('"').expect("end") + start;
    text[start..end].to_string()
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

fn wait_until(ready: impl FnMut() -> bool, message: &str) {
    wait_for(Duration::from_secs(15), ready, message)
}

fn wait_for(timeout: Duration, mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m28-{name}-{}", std::process::id()));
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

#[path = "support/human.rs"]
mod human;

#[path = "support/temp.rs"]
mod temp;

#[test]
fn an_unvouched_attach_is_rejected() {
    let mut live = Bus::open();
    let request = format!(
        r#"{{"method":"view.attach","params":{{"secret":"{}"}}}}"#,
        live.view_secret()
    );
    let (reply, bytes) = live.call(&request, false, false);
    assert!(reply.contains("Rejected"), "{reply}");
    assert!(bytes.is_empty());
    assert!(human::attach(&mut live).contains("token"));
}
