use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn the_server_stores_tasks_and_does_not_invent_them() {
    let dir = scratch("tasks");
    let state = dir.join("state");
    fs::create_dir_all(&state).expect("state");
    let commands = dir.join("commands");
    let socket = format!(
        "{}/ptyra-m25-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = script(&commands);
    let mut server = spawn(&shell, &socket, &state);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket");
    ext::install(&socket, "tasks", env!("CARGO_BIN_EXE_tasks"));
    wait_until(
        || rpc(&socket, 1, "pane.read", r#"{"target":"live"}"#).contains("decoy-screen"),
        "decoy on screen",
    );

    let empty = rpc(&socket, 2, "task.list", "{}");
    assert!(empty.contains("\"result\":[]"), "{empty}");
    let pane = field(&rpc(&socket, 3, "pane.list", "{}"), "id");
    let created = rpc(
        &socket,
        4,
        "task.create",
        &format!(
            r#"{{"title":"Ship the pane","pane":"{pane}","role":"owner","budget":3,"retries":2}}"#
        ),
    );
    assert!(created.contains("\"id\":\"t1\""), "{created}");
    assert!(created.contains("Ship the pane"), "{created}");
    assert!(
        created.contains(&format!("\"pane\":\"{pane}\"")),
        "{created}"
    );
    assert!(created.contains("\"column\":\"open\""), "{created}");
    assert!(!created.contains("role"), "{created}");
    assert!(!created.contains("budget"), "{created}");
    assert!(!created.contains("retries"), "{created}");
    let other = rpc(&socket, 5, "task.create", r#"{"title":"Other"}"#);
    assert!(other.contains("\"id\":\"t2\""), "{other}");

    let listed = rpc(&socket, 6, "task.list", "{}");
    assert!(listed.contains("\"id\":\"t1\""), "{listed}");
    assert!(listed.contains("\"id\":\"t2\""), "{listed}");
    assert!(listed.contains("Ship the pane"), "{listed}");
    assert!(listed.contains(&format!("\"pane\":\"{pane}\"")), "{listed}");
    assert!(!listed.contains("decoy-screen"), "{listed}");
    assert!(!listed.contains("decoy-title"), "{listed}");
    assert!(!listed.contains("role"), "{listed}");
    assert!(!listed.contains("budget"), "{listed}");
    assert!(!listed.contains("retries"), "{listed}");
    let typed = fs::read_to_string(&commands).unwrap_or_default();
    assert!(!typed.contains("Ship the pane"), "{typed}");
    let screen = rpc(&socket, 7, "pane.read", r#"{"target":"live"}"#);
    assert!(screen.contains("decoy-screen"), "{screen}");
    assert!(!screen.contains("Ship the pane"), "{screen}");

    let moved = rpc(&socket, 8, "task.move", r#"{"id":"t1","column":"done"}"#);
    assert!(moved.contains("\"column\":\"done\""), "{moved}");
    let after = rpc(&socket, 9, "task.list", "{}");
    assert!(after.contains("\"id\":\"t1\""), "{after}");
    assert!(after.contains("\"column\":\"done\""), "{after}");
    assert!(after.contains("\"id\":\"t2\""), "{after}");
    assert!(after.contains("\"column\":\"open\""), "{after}");

    stop(&mut server);
    let server = spawn(&shell, &socket, &state);
    let _keep = Reap(server);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket again");
    wait_until(
        || rpc(&socket, 11, "extension.list", "{}").contains("\"state\":\"running\""),
        "tasks after restart",
    );
    let kept = rpc(&socket, 10, "task.list", "{}");
    assert!(kept.contains("\"id\":\"t1\""), "{kept}");
    assert!(kept.contains("\"column\":\"done\""), "{kept}");
    assert!(kept.contains(&format!("\"pane\":\"{pane}\"")), "{kept}");
    assert!(kept.contains("\"id\":\"t2\""), "{kept}");
    assert!(kept.contains("\"column\":\"open\""), "{kept}");
    assert!(!kept.contains("decoy-screen"), "{kept}");
    assert!(!kept.contains("role"), "{kept}");
}

fn script(commands: &std::path::Path) -> PathBuf {
    let shell = commands.parent().expect("parent").join("shell.sh");
    fs::write(
        &shell,
        format!(
            "#!/bin/sh\n\
             printf '\\033]0;decoy-title\\007'\n\
             printf 'decoy-screen\\n'\n\
             printf '\\033]133;A\\007'\n\
             while read cmd; do\n\
             printf '%s\\n' \"$cmd\" >> '{}'\n\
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
    shell
}

fn spawn(shell: &std::path::Path, socket: &str, state: &std::path::Path) -> std::process::Child {
    Command::new(ext::ptyra_bin())
        .arg("serve")
        .env("SHELL", shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", socket)
        .env("PTYRA_STATE", state)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve")
}

fn stop(server: &mut std::process::Child) {
    let _ = Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        if server.try_wait().ok().flatten().is_some() {
            return;
        }
        thread::sleep(Duration::from_millis(30));
    }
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

fn field(text: &str, key: &str) -> String {
    let pattern = format!("\"{key}\":\"");
    let start = text.find(&pattern).unwrap_or_else(|| panic!("{text}")) + pattern.len();
    let end = text[start..].find('"').expect("end") + start;
    text[start..end].to_string()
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
    let dir = temp::dir().join(format!("ptyra-m25-{name}-{}", std::process::id()));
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

#[test]
fn reads_original_board_without_rewriting_it() {
    let dir = scratch("legacy");
    let socket = dir.join("s").to_str().unwrap().to_owned();
    let path = dir.join("tasks.json");
    let board = r#"[{"id":"t1","title":"Legacy","pane":null,"column":"open"}]"#;
    fs::write(&path, board).unwrap();
    let _server = Reap(spawn(&script(&dir.join("commands")), &socket, &dir));
    wait_until(|| std::path::Path::new(&socket).exists(), "socket");
    ext::install(&socket, "tasks", env!("CARGO_BIN_EXE_tasks"));
    assert!(rpc(&socket, 1, "task.list", "{}").contains("Legacy"));
    thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for id in 2..14 {
                    let reply = rpc(&socket, id, "task.list", "{}");
                    assert!(reply.contains("Legacy"), "{reply}");
                }
            });
        }
    });
    assert_eq!(fs::read_to_string(path).unwrap(), board);
}
