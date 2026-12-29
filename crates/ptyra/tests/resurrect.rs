use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ptyra::{Index, Log};
use serde_json::{json, Value};

#[test]
fn an_empty_prompt_keeps_null_via_after_restart() {
    let dir = temp::dir();
    let state = dir.join("state");
    let path = dir.join("control");
    let socket = path.to_str().unwrap();
    let start = || {
        let server = serve(&PathBuf::from("/bin/bash"), &state, socket);
        let guard = Reap(server.id());
        wait_until(|| path.exists(), "socket");
        wait_value(|| rpc(socket, 1, "view.frame", "{}"), r#""status":"edit"#);
        (server, guard)
    };
    let call = |method, params: Value| {
        let reply = rpc(socket, 2, method, &params.to_string());
        serde_json::from_str::<Value>(&reply).unwrap()["result"].clone()
    };

    let (mut server, guard) = start();
    let pane = call("pane.list", json!({}))[0]["id"].clone();
    let list = || call("block.list", json!({"pane":pane}));
    let live = list();
    assert!(live[0]["id"].is_string(), "{live}");
    assert_eq!(live[0].get("via"), Some(&Value::Null));
    assert!(Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .status()
        .unwrap()
        .success());
    wait_until(|| server.try_wait().unwrap().is_some(), "server exit");
    drop(guard);

    let (_server, _guard) = start();
    let recovered = list();
    assert_eq!(recovered[0]["id"], live[0]["id"]);
    assert_eq!(recovered[0]["command_typed"], "");
    assert_eq!(recovered[0]["state"], "aborted");
    assert_eq!(recovered[0].get("via"), Some(&Value::Null), "{recovered}");
    let events = call("events.subscribe", json!({"filter":"blocks"}));
    assert_eq!(events["snapshot"][0], recovered[0]);
}

#[test]
fn closing_every_pane_then_restarting_does_not_reuse_ids() {
    let dir = temp::dir();
    let state = dir.join("state");
    let path = dir.join("control");
    let socket = path.to_str().unwrap();
    let call = |method, params: Value| {
        let reply = rpc(socket, 1, method, &params.to_string());
        serde_json::from_str::<Value>(&reply).expect("reply")["result"].clone()
    };
    let start = |command| {
        let server = serve(&PathBuf::from("/bin/bash"), &state, socket);
        let guard = Reap(server.id());
        wait_until(|| path.exists(), "socket");
        wait_value(|| rpc(socket, 2, "view.frame", "{}"), r#""status":"edit"#);
        let pane = call("pane.list", json!({}))[0].clone();
        let result = call(
            "block.run",
            json!({"command":command,"wait":true,"timeout":1500}),
        );
        assert_eq!(result["block"]["state"], "finished", "{result}");
        (
            server,
            guard,
            pane,
            result["block"]["id"].as_str().unwrap().to_owned(),
        )
    };
    let close = |mut server: std::process::Child, pane: &Value| {
        call("pane.close", json!({"pane":pane["id"]}));
        wait_until(|| server.try_wait().unwrap().is_some(), "last pane exit");
    };

    let (first, guard, old, kept) = start("echo firstsession");
    close(first, &old);
    drop(guard);
    let index = Index::open(&state.join("index.sqlite"));
    let offsets = index.output_row(&kept).unwrap();
    let old_ids = index.ids_by_out_start(old["id"].as_str().unwrap());
    let (second, _guard, new, fresh) = start("echo secondsession");
    for key in ["id", "workspace", "tab"] {
        assert_ne!(new[key], old[key], "{key}");
    }
    assert!(
        old_ids.iter().all(|id| id_number(&fresh) > id_number(id)),
        "{fresh} after {old_ids:?}"
    );
    let listed = call("block.list", json!({"pane":old["id"],"filter":"finished"}));
    assert_eq!(listed[0]["id"], kept, "{listed}");
    assert_eq!(listed[0]["command_typed"], "echo firstsession");
    assert_eq!(listed[0]["state"], "finished");
    assert_eq!(listed[0]["via"], "api");
    close(second, &new);

    let after = Log::open(&state);
    assert_eq!(index.output_row(&kept).unwrap(), offsets);
    assert!(
        after.block(&fresh).unwrap().out_start.unwrap()
            >= after.block(&kept).unwrap().out_end.unwrap()
    );
    let bytes = after.read_output(&kept).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("firstsession"));
    assert!(!String::from_utf8_lossy(&bytes).contains("secondsession"));
    assert!(String::from_utf8_lossy(&after.read_output(&fresh).unwrap()).contains("secondsession"));
    assert_eq!(index.search("firstsession"), [kept]);
    assert_eq!(index.search("secondsession"), [fresh]);
}

#[test]
fn saved_scrollback_returns_above_the_new_shell_and_is_never_input() {
    let dir = temp::dir();
    let state = dir.join("state");
    let path = dir.join("control");
    let socket = path.to_str().unwrap();
    let start = || {
        let server = serve(&PathBuf::from("/bin/bash"), &state, socket);
        let guard = Reap(server.id());
        wait_until(|| path.exists(), "socket");
        wait_value(|| rpc(socket, 1, "view.frame", "{}"), r#""status":"edit"#);
        (server, guard)
    };
    // The typed command never contains the printed token, so only output can carry it.
    let (mut server, guard) = start();
    let ran = rpc(
        socket,
        2,
        "block.run",
        r#"{"command":"printf 'restore%s\\n' token","wait":true,"timeout":1500}"#,
    );
    assert!(ran.contains("finished"), "{ran}");
    assert!(Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .status()
        .unwrap()
        .success());
    wait_until(|| server.try_wait().unwrap().is_some(), "server exit");
    drop(guard);
    let saved = state.join("scrollback.json");
    assert!(fs::read_to_string(&saved).unwrap().contains("restoretoken"));
    assert_eq!(
        fs::metadata(&saved).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let (_server, _guard) = start();
    let attached = rpc(socket, 3, "view.attach", &attach::params(socket, "{}"));
    let page = rpc(
        socket,
        4,
        "view.scroll",
        &view::params(&attached, r#"{"rows":40,"line":0}"#),
    );
    assert!(page.contains("restoretoken"), "{page}");
    let live = rpc(socket, 5, "pane.read", r#"{"target":"live"}"#);
    assert!(!live.contains("restoretoken"), "{live}");
    let mut typed = Vec::new();
    for segment in fs::read_dir(state.join("pty_in")).unwrap() {
        typed.extend(fs::read(segment.unwrap().path()).unwrap());
    }
    let typed = String::from_utf8_lossy(&typed);
    assert!(typed.contains("printf 'restore%s"), "{typed}");
    assert!(!typed.contains("restoretoken"), "{typed}");
}

#[test]
fn the_next_start_brings_each_saved_pane_back() {
    let dir = scratch("resurrect");
    let state = dir.join("state");
    let report = dir.join("report");
    let work = dir.join("work");
    fs::create_dir(&work).expect("work");
    let socket = format!(
        "{}/ptyra-m27-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let first = script(
        &dir.join("first.sh"),
        &format!(
            "#!/bin/sh\n\
             trap 'exit' HUP\n\
             printf '%s %s %s %s\\n' \"$PTYRA_PANE_ID\" \"$(pwd)\" \"$0\" \"$$\" >> {}\n\
             printf '\\033]133;A\\007'\n\
             read cmd\n\
             printf 'kept-bytes\\n'\n\
             printf '\\033]133;B\\007\\033]133;C\\007\\033]133;D;0\\007'\n\
             printf '\\033]133;A\\007'\n\
             sleep 60\n",
            report.display()
        ),
    );
    let other = script(
        &dir.join("other.sh"),
        &format!(
            "#!/bin/sh\n\
             trap 'exit' HUP\n\
             printf 'other %s %s\\n' \"$PTYRA_PANE_ID\" \"$0\" >> {}\n\
             printf '\\033]133;A\\007'\n\
             sleep 60\n",
            report.display()
        ),
    );

    let mut server = serve(&first, &state, &socket);
    let server_pid = server.id();
    let _keep = Reap(server_pid);
    wait_until(|| Path::new(&socket).exists(), "socket");
    let primary = field(&rpc(&socket, 1, "pane.list", "{}"), "id");
    let work_id = field(
        &rpc(
            &socket,
            2,
            "pane.create",
            &format!(r#"{{"cwd":"{}"}}"#, work.display()),
        ),
        "id",
    );
    let closed = field(&rpc(&socket, 3, "pane.create", "{}"), "id");
    rpc(
        &socket,
        4,
        "pane.close",
        &format!(r#"{{"pane":"{closed}"}}"#),
    );
    let fragile = field(&rpc(&socket, 5, "pane.create", "{}"), "id");
    wait_until(
        || lines_for(&report, &primary).len() == 1 && lines_for(&report, &work_id).len() == 1,
        "first shells",
    );
    wait_until(|| lines_for(&report, &fragile).len() == 1, "fragile shell");
    let closed_lines = lines_for(&report, &closed).len();
    wait_until(
        || rpc(&socket, 6, "view.frame", "{}").contains("\"status\":\"edit"),
        "prompt",
    );
    let ran = rpc(&socket, 7, "block.run", r#"{"command":"keepme"}"#);
    assert!(ran.contains("keepme"), "{ran}");
    let kept = field(&ran, "id");
    let _ = wait_value(
        || {
            rpc(
                &socket,
                8,
                "pane.read",
                &format!(r#"{{"target":"live","pane":"{primary}"}}"#),
            )
        },
        "kept-bytes",
    );

    let old_primary = pid_of(&report, &primary);
    let old_work = pid_of(&report, &work_id);
    let _ = Command::new("kill")
        .args(["-TERM", &server_pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    wait_until(|| server.try_wait().ok().flatten().is_some(), "server exit");
    wait_until(
        || !alive(old_primary) && !alive(old_work),
        "old shells exit",
    );
    drop(_keep);

    let layout = state.join("layout.json");
    assert!(layout.is_file(), "layout.json");
    break_shell(&layout, &fragile);

    let mut again = serve(&other, &state, &socket);
    let again_pid = again.id();
    let _keep = Reap(again_pid);
    wait_until(|| Path::new(&socket).exists(), "socket again");
    wait_until(
        || lines_for(&report, &primary).len() == 2 && lines_for(&report, &work_id).len() == 2,
        "restored shells",
    );
    let listed = rpc(&socket, 9, "pane.list", "{}");
    assert!(
        listed.contains(&format!("\"id\":\"{primary}\"")),
        "{listed}"
    );
    assert!(
        listed.contains(&format!("\"id\":\"{work_id}\"")),
        "{listed}"
    );
    assert!(
        listed.contains(&format!("\"id\":\"{fragile}\"")),
        "{listed}"
    );
    assert!(
        !listed.contains(&format!("\"id\":\"{closed}\"")),
        "{listed}"
    );
    assert!(pane_flag(&listed, &fragile, "aborted"), "{listed}");
    assert!(!pane_flag(&listed, &primary, "aborted"), "{listed}");
    assert!(!pane_flag(&listed, &work_id, "aborted"), "{listed}");
    assert_eq!(lines_for(&report, &fragile).len(), 1, "aborted pane ran");
    assert_eq!(
        lines_for(&report, &closed).len(),
        closed_lines,
        "closed pane ran"
    );
    let report_text = fs::read_to_string(&report).unwrap_or_default();
    assert!(!report_text.contains("other "), "{report_text}");

    let restored_work = last_line(&report, &work_id);
    assert_eq!(
        fs::canonicalize(&restored_work[1]).unwrap(),
        fs::canonicalize(&work).unwrap(),
        "{restored_work:?}"
    );
    assert!(restored_work[2].ends_with("first.sh"), "{restored_work:?}");
    let restored_primary = last_line(&report, &primary);
    assert!(
        restored_primary[2].ends_with("first.sh"),
        "{restored_primary:?}"
    );
    assert!(alive(pid_of(&report, &primary)), "primary died");
    assert!(alive(pid_of(&report, &work_id)), "work pane died");
    assert!(!alive(old_primary), "old primary still alive");
    assert!(!alive(old_work), "old work pane still alive");

    let created = field(&rpc(&socket, 10, "pane.create", "{}"), "id");
    assert_ne!(created, closed);
    assert_ne!(created, primary);
    assert_ne!(created, work_id);
    assert_ne!(created, fragile);
    assert!(
        id_number(&created) > id_number(&closed),
        "{created} reused {closed}"
    );

    let _ = Command::new("kill")
        .args(["-TERM", &again_pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    wait_until(|| again.try_wait().ok().flatten().is_some(), "second exit");
    drop(_keep);

    let log = Log::open(&state);
    let text = String::from_utf8_lossy(&log.read_output(&kept).unwrap_or_default()).into_owned();
    assert!(text.contains("kept-bytes"), "{text}");
    assert_eq!(log.block(&kept).unwrap().state, "finished");
    let _ = fs::remove_dir_all(&dir);
}

fn break_shell(path: &Path, pane: &str) {
    let text = fs::read_to_string(path).expect("layout");
    let mut value: Value = serde_json::from_str(&text).expect("layout json");
    let panes = value["panes"].as_array_mut().expect("panes");
    let item = panes
        .iter_mut()
        .find(|item| item["id"].as_str() == Some(pane))
        .expect("fragile pane");
    item["shell"] = Value::String("/no/such/ptyra-m27-shell".to_string());
    fs::write(path, value.to_string()).expect("rewrite layout");
}

fn lines_for(path: &Path, id: &str) -> Vec<Vec<String>> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(split_line)
        .filter(|line| line.first().map(String::as_str) == Some(id))
        .collect()
}

fn last_line(path: &Path, id: &str) -> Vec<String> {
    lines_for(path, id)
        .pop()
        .unwrap_or_else(|| panic!("no line for {id}"))
}

fn pid_of(path: &Path, id: &str) -> u32 {
    last_line(path, id)
        .get(3)
        .and_then(|pid| pid.parse().ok())
        .unwrap_or(0)
}

fn split_line(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_string).collect()
}

fn pane_flag(list: &str, id: &str, flag: &str) -> bool {
    let value: Value = serde_json::from_str(list).unwrap_or(Value::Null);
    value["result"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|pane| pane["id"].as_str() == Some(id) && pane[flag].as_bool() == Some(true))
}

fn id_number(id: &str) -> u64 {
    id.trim_start_matches(|ch: char| !ch.is_ascii_digit())
        .parse()
        .unwrap_or(0)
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

fn alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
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
        .set_read_timeout(Some(Duration::from_secs(30)))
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
    let dir = temp::dir().join(format!("ptyra-m27-{name}-{}", std::process::id()));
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

#[path = "support/attach.rs"]
mod attach;

#[path = "support/view.rs"]
mod view;
