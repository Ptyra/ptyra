use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn create_and_split_start_shells_and_layout_stays_on_the_server() {
    let dir = scratch("panes");
    let socket = format!(
        "{}/ptyra-m16-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        "#!/bin/sh\necho \"live-$PTYRA_PANE_ID\"\nsleep 60\n",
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
    wait_screen(&socket, &primary);

    let created = rpc(&socket, 2, "pane.create", "{}");
    let pane = first_id(&created);
    assert_ne!(pane, primary, "{created}");
    assert!(
        created.contains(&format!("\"keyboard\":\"{primary}\"")),
        "{created}"
    );
    wait_screen(&socket, &pane);
    let primary_view = view(&socket, &primary);
    let pane_view = view(&socket, &pane);
    assert!(
        primary_view.contains(&format!("live-{primary}")),
        "{primary_view}"
    );
    assert!(
        !primary_view.contains(&format!("live-{pane}")),
        "{primary_view}"
    );
    assert!(pane_view.contains(&format!("live-{pane}")), "{pane_view}");
    assert!(
        !pane_view.contains(&format!("live-{primary}")),
        "{pane_view}"
    );

    let split = rpc(
        &socket,
        3,
        "pane.split",
        &format!(r#"{{"pane":"{pane}","direction":"below"}}"#),
    );
    let split_id = first_id(&split);
    assert!(
        split.contains(&format!("\"keyboard\":\"{primary}\"")),
        "{split}"
    );
    wait_screen(&socket, &split_id);
    let split_view = view(&socket, &split_id);
    assert!(
        split_view.contains(&format!("live-{split_id}")),
        "{split_view}"
    );
    assert!(
        !split_view.contains(&format!("live-{primary}")),
        "{split_view}"
    );

    let focused = rpc(
        &socket,
        4,
        "pane.split",
        &format!(r#"{{"pane":"{primary}","direction":"below","focus":true}}"#),
    );
    let focused_id = first_id(&focused);
    assert!(
        focused.contains(&format!("\"keyboard\":\"{focused_id}\"")),
        "{focused}"
    );

    let tab = rpc(&socket, 5, "tab.create", "{}");
    let tab_id = first_id(&tab);
    assert!(tab_id.starts_with('t'), "{tab}");
    assert!(
        tab.contains(&format!("\"keyboard\":\"{focused_id}\"")),
        "{tab}"
    );

    let moved = rpc(
        &socket,
        6,
        "pane.move",
        &format!(r#"{{"pane":"{pane}","tab":"{tab_id}"}}"#),
    );
    let moved_json: serde_json::Value = serde_json::from_str(&moved).unwrap();
    assert!(
        moved_json["result"]["layout"]["panes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == pane.as_str() && item["tab"] == tab_id.as_str()),
        "{moved}"
    );
    assert!(
        moved.contains(&format!("\"keyboard\":\"{focused_id}\"")),
        "{moved}"
    );

    let zoomed = rpc(&socket, 7, "pane.zoom", &format!(r#"{{"pane":"{pane}"}}"#));
    let zoomed_json: serde_json::Value = serde_json::from_str(&zoomed).unwrap();
    assert!(
        zoomed_json["result"]["layout"]["panes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == pane.as_str()
                && item["tab"] == tab_id.as_str()
                && item["zoomed"] == true),
        "{zoomed}"
    );

    let events = rpc(
        &socket,
        8,
        "events.subscribe",
        r#"{"filter":"layout","since":0}"#,
    );
    assert!(events.contains(&format!("\"id\":\"{pane}\"")), "{events}");
    assert!(events.contains("\"zoomed\":true"), "{events}");
    assert!(events.contains(&format!("\"id\":\"{tab_id}\"")), "{events}");

    let _ = fs::remove_file(&socket);
    let _ = fs::remove_dir_all(&dir);
}

fn view(socket: &str, pane: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("attach")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", socket)
        .env("PTYRA_PANE", pane)
        .stdin(Stdio::null())
        .output()
        .expect("attach");
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    assert!(
        output.status.success(),
        "attach failed: {} {text}",
        String::from_utf8_lossy(&output.stderr)
    );
    text
}

fn wait_screen(socket: &str, pane: &str) {
    let needle = format!("live-{pane}");
    wait_until(|| view(socket, pane).contains(&needle), "pane screen");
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
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).expect("read");
    line
}

fn first_id(text: &str) -> String {
    let key = "\"id\":\"";
    let start = text.find(key).expect(text) + key.len();
    let end = text[start..].find('"').expect("id end") + start;
    text[start..end].to_string()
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
    let dir = temp::dir().join(format!("ptyra-m16-{name}-{}", std::process::id()));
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

#[path = "support/temp.rs"]
mod temp;
