use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ptyra::{Index, Log};

#[test]
fn the_running_server_keeps_finished_blocks_when_the_processes_die() {
    let dir = scratch("durable");
    let state = dir.join("state");
    let pids = dir.join("pids");
    let commands = dir.join("commands");
    let socket = format!(
        "{}/ptyra-m20-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let first = script(
        &dir.join("first.sh"),
        &format!(
            "#!/bin/sh\n\
             echo $$ >> {}\n\
             trap 'echo hup >> {}; exit' HUP\n\
             printf '\\033]133;A\\007'\n\
             read cmd\n\
             printf 'kept-bytes\\n'\n\
             printf '\\033]133;B\\007\\033]133;C\\007\\033]133;D;0\\007'\n\
             printf '\\033]133;A\\007'\n\
             read cmd\n\
             printf '\\033]133;B\\007\\033]133;C\\007'\n\
             printf '\\033[?1049h'\n\
             printf 'only-alt\\n'\n\
             sleep 60\n",
            pids.display(),
            dir.join("hup").display()
        ),
    );
    let second = script(
        &dir.join("second.sh"),
        &format!(
            "#!/bin/sh\n\
             echo $$ >> {}\n\
             printf '\\033]133;A\\007'\n\
             read cmd\n\
             printf '%s\\n' \"$cmd\" >> {}\n\
             sleep 60\n",
            pids.display(),
            commands.display()
        ),
    );

    let mut server = serve(&first, &state, &socket);
    let server_pid = server.id();
    let _keep = Reap(server_pid);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket");
    let listed = rpc(&socket, 1, "pane.list", "{}");
    let primary = field(&listed, "id");
    rpc(&socket, 2, "pane.create", "{}");
    wait_until(|| pid_lines(&pids).len() >= 2, "two shells");
    let old_pids = pid_lines(&pids);
    wait_until(
        || rpc(&socket, 3, "view.frame", "{}").contains("\"status\":\"edit"),
        "prompt",
    );
    let ran = rpc(
        &socket,
        4,
        "block.run",
        r#"{"command":"keepme","idempotency_key":"once"}"#,
    );
    assert!(ran.contains("keepme"), "{ran}");
    let kept = field(&ran, "id");
    let _ = wait_value(
        || {
            rpc(
                &socket,
                5,
                "block.list",
                &format!(r#"{{"pane":"{primary}"}}"#),
            )
        },
        "keepme",
    );
    let _ = wait_value(
        || {
            rpc(
                &socket,
                6,
                "pane.read",
                &format!(r#"{{"target":"live","pane":"{primary}"}}"#),
            )
        },
        "kept-bytes",
    );
    wait_until(
        || rpc(&socket, 7, "view.frame", "{}").contains("\"status\":\"edit"),
        "next prompt",
    );
    rpc(&socket, 8, "input.release", "{}");
    let hidden = rpc(&socket, 9, "block.run", r#"{"command":"hideme"}"#);
    assert!(hidden.contains("hideme"), "{hidden}");
    let hidden_id = field(&hidden, "id");
    let _ = wait_value(
        || {
            rpc(
                &socket,
                9,
                "block.list",
                &format!(r#"{{"pane":"{primary}"}}"#),
            )
        },
        "\"fullscreen\":true",
    );

    let secret = fs::read(state.join("view.secret")).unwrap();
    let _ = Command::new("kill")
        .args(["-TERM", &server_pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    wait_until(|| server.try_wait().ok().flatten().is_some(), "server exit");
    for path in [
        state.join("view.secret"),
        state.join("ptyra.pid"),
        PathBuf::from(&socket),
        PathBuf::from(format!("{socket}.pid")),
        temp::dir().join(format!("ptyra-{server_pid}.grid.sock")),
    ] {
        assert!(path.symlink_metadata().is_err(), "{}", path.display());
    }
    for pid in &old_pids {
        wait_until(|| !alive(*pid), "old shell exit");
    }
    drop(_keep);
    assert!(state.join("records.jsonl").is_file(), "records.jsonl");
    assert!(
        fs::read_dir(state.join("pty_out"))
            .ok()
            .and_then(|mut dir| dir.next())
            .is_some(),
        "pty_out"
    );
    assert!(
        fs::read_dir(state.join("pty_in"))
            .ok()
            .and_then(|mut dir| dir.next())
            .is_some(),
        "pty_in"
    );
    assert!(state.join("index.sqlite").is_file(), "index");

    let mut again = serve(&second, &state, &socket);
    let again_pid = again.id();
    let _keep = Reap(again_pid);
    wait_until(|| std::path::Path::new(&socket).exists(), "socket again");
    assert_ne!(fs::read(state.join("view.secret")).unwrap(), secret);
    wait_until(
        || rpc(&socket, 10, "view.frame", "{}").contains("\"status\":\"edit"),
        "second prompt",
    );
    let replay = rpc(
        &socket,
        11,
        "block.run",
        r#"{"command":"keepme","idempotency_key":"once"}"#,
    );
    assert!(replay.contains(&format!("\"id\":\"{kept}\"")), "{replay}");
    thread::sleep(Duration::from_millis(300));
    let echoed = fs::read_to_string(&commands).unwrap_or_default();
    assert!(!echoed.contains("keepme"), "{echoed}");
    let panes = rpc(&socket, 12, "pane.list", "{}");
    assert_eq!(panes.matches("\"id\":\"").count(), 2, "{panes}");
    wait_until(|| pid_lines(&pids).len() >= 3, "new shell");
    let now = pid_lines(&pids);
    assert!(alive(*now.last().unwrap()), "new shell died");
    for pid in &old_pids {
        assert!(!alive(*pid), "restart respawned {pid}");
    }
    let _ = Command::new("kill")
        .args(["-TERM", &again_pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    wait_until(|| again.try_wait().ok().flatten().is_some(), "second exit");
    drop(_keep);

    let log = Log::open(&state);
    let finished = log.read_output(&kept).unwrap_or_default();
    let text = String::from_utf8_lossy(&finished);
    assert!(text.contains("kept-bytes"), "{text}");
    assert!(
        !text.contains("only-alt"),
        "later output leaked into {kept}"
    );
    let finishes = log
        .durable_record()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|row| row["id"] == kept && row["state"] == "finished")
        .count();
    assert_eq!(finishes, 1);
    assert_eq!(log.block(&kept).unwrap().state, "finished");
    assert_eq!(log.block(&hidden_id).unwrap().state, "aborted");
    let index = Index::open(&state.join("index.sqlite"));
    assert_eq!(
        index.output_row(&kept).unwrap().2,
        log.block(&kept).unwrap().out_end.map(|end| end as i64)
    );
    assert!(
        index.search("keepme").contains(&kept),
        "search missed keepme"
    );
    assert!(
        index.search("hideme").is_empty(),
        "fullscreen block was searched"
    );
    let _ = fs::remove_dir_all(&dir);
}

fn serve(shell: &PathBuf, state: &PathBuf, socket: &str) -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("SHELL", shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_STATE", state)
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve")
}

fn script(path: &PathBuf, text: &str) -> PathBuf {
    fs::write(path, text).expect("script");
    let mut perms = fs::metadata(path).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).expect("chmod");
    path.clone()
}

fn pid_lines(path: &PathBuf) -> Vec<u32> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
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
    let dir = temp::dir().join(format!("ptyra-m20-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

struct Reap(u32);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-TERM", &self.0.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        thread::sleep(Duration::from_millis(50));
        let _ = Command::new("kill")
            .args(["-KILL", &self.0.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[path = "support/temp.rs"]
mod temp;
