use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn a_window_shows_the_same_session_and_closing_it_leaves_the_shell() {
    let dir = scratch("window");
    let socket = format!(
        "{}/ptyra-m19-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        "#!/bin/sh\n\
         echo \"pid-$$\"\n\
         printf 'ready\\n'\n\
         printf '\\033]133;A\\007'\n\
         read cmd\n\
         printf '\\033]133;B\\007\\033]133;C\\007\\033]133;D;0\\007'\n\
         sleep 60\n",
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
    let server_pid = server.id();
    let _keep = Reap(server);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket");
    ext::install(&socket, "window", env!("CARGO_BIN_EXE_ptyra-window"));

    let listed = rpc(&socket, 1, "pane.list", "{}");
    let primary = field(&listed, "id");
    wait_until(
        || rpc(&socket, 2, "view.frame", "{}").contains("\"status\":\"edit\""),
        "prompt",
    );
    let attached = rpc(&socket, 2, "view.attach", &attach::params(&socket, "{}"));
    rpc(
        &socket,
        3,
        "view.input",
        &view::params(&attached, r#"{"keys":"make"}"#),
    );
    rpc(
        &socket,
        4,
        "view.input",
        &view::params(&attached, r#"{"keys":"\n"}"#),
    );
    let frame = wait_value(|| rpc(&socket, 5, "view.frame", "{}"), "make");
    assert!(frame.contains(&primary), "{frame}");
    assert!(frame.contains("make"), "{frame}");
    let opened = rpc(&socket, 6, "ask.open", r#"{"prompt":"ship?"}"#);
    assert!(opened.contains("ship?"), "{opened}");
    let shared = rpc(&socket, 7, "view.frame", "{}");
    assert!(shared.contains("\"prompt\":\"ship?\""), "{shared}");
    let shell_pid = pid_from(&rpc(
        &socket,
        8,
        "pane.read",
        &format!(r#"{{"target":"live","pane":"{primary}"}}"#),
    ));

    let mut window = Command::new(ext::ptyra_bin())
        .arg("window")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &socket)
        .env_remove("PTYRA_STATE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("window");
    let window_pid = window.id();
    let window_in = window.stdin.take().expect("stdin");
    let window_out = window.stdout.take().expect("stdout");
    let window_err = window.stderr.take().expect("stderr");
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut lines = BufReader::new(window_out);
        let mut line = String::new();
        while lines.read_line(&mut line).unwrap_or(0) > 0 {
            if tx.send(line.clone()).is_err() {
                break;
            }
            line.clear();
        }
    });
    let mut shown = String::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        while let Ok(line) = rx.try_recv() {
            shown.push_str(&line);
        }
        if shown.contains(&primary) && shown.contains("make") && shown.contains("ship?") {
            break;
        }
        thread::sleep(Duration::from_millis(30));
    }
    let titles = window_names(window_pid);
    assert!(
        shown.contains(&primary) && shown.contains("make") && shown.contains("ship?"),
        "window stdout:\n{shown}\nstderr:\n{}\ntitles:\n{titles}",
        read_all(window_err)
    );
    assert!(
        titles.contains(&primary) || titles.contains("ptyra"),
        "no native window for {window_pid}: {titles}"
    );
    let again = rpc(&socket, 9, "view.frame", "{}");
    assert!(again.contains(&primary), "{again}");
    assert!(again.contains("make"), "{again}");
    assert!(again.contains("\"prompt\":\"ship?\""), "{again}");

    drop(window_in);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        if window.try_wait().ok().flatten().is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(30));
    }
    let status = window.try_wait().expect("wait");
    assert!(status.is_some(), "closing the window did not detach");
    assert!(alive(server_pid), "server exited with the window");
    assert!(alive(shell_pid), "shell exited with the window");
    let after = rpc(&socket, 10, "view.frame", "{}");
    assert!(after.contains(&primary), "{after}");
    assert!(after.contains("make"), "{after}");
    assert!(after.contains("\"prompt\":\"ship?\""), "{after}");
    let panes = rpc(&socket, 11, "pane.list", "{}");
    assert!(panes.contains(&format!("\"id\":\"{primary}\"")), "{panes}");
}

fn window_names(pid: u32) -> String {
    let script = r#"
import CoreGraphics
import Foundation
let pid = Int(CommandLine.arguments[1])!
let info = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as! [[String: Any]]
for window in info {
    if (window[kCGWindowOwnerPID as String] as? Int) == pid {
        let owner = window[kCGWindowOwnerName as String] as? String ?? ""
        let name = window[kCGWindowName as String] as? String ?? ""
        print(owner)
        print(name)
    }
}
"#;
    let file = temp::dir().join(format!("ptyra-m19-windows-{}.swift", std::process::id()));
    let _ = fs::write(&file, script);
    let output = Command::new("swift")
        .arg(&file)
        .arg(pid.to_string())
        .output();
    match output {
        Ok(output) => format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(err) => format!("swift failed: {err}"),
    }
}

fn pid_from(text: &str) -> u32 {
    let key = "pid-";
    let start = text.find(key).unwrap_or_else(|| panic!("{text}")) + key.len();
    let digits: String = text[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    digits.parse().unwrap_or_else(|_| panic!("{text}"))
}

fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn read_all(mut reader: impl Read) -> String {
    let mut buf = String::new();
    let _ = reader.read_to_string(&mut buf);
    buf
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
    while start.elapsed() < Duration::from_secs(4) {
        last = probe();
        if last.contains(needle) {
            return last;
        }
        thread::sleep(Duration::from_millis(30));
    }
    last
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(30));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m19-{name}-{}", std::process::id()));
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

#[path = "../../../crates/ptyra/tests/support/view.rs"]
mod view;

#[path = "../../../crates/ptyra/tests/support/attach.rs"]
mod attach;

#[path = "../../../crates/ptyra/tests/support/temp.rs"]
mod temp;

#[path = "../../test-support/ext.rs"]
mod ext;
