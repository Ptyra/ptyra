use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn defaults() -> Value {
    json!({"disk":"block", "delete":"ask", "push":"ask", "discard":"ask"})
}

#[test]
fn defaults_block_disk_and_ask_the_rest() {
    let server = Server::start("defaults");
    assert_eq!(json(&server.rpc("guard.get", "{}"))["result"], defaults());
}

#[test]
fn guard_set_needs_a_view_token() {
    let server = Server::start("token");
    let attached = server.rpc("view.attach", "{}");
    for params in [
        json!({"guards": defaults()}),
        json!({"client":json(&attached)["result"]["id"], "token":"wrong", "guards":defaults()}),
    ] {
        let reply = server.rpc("guard.set", &params.to_string());
        assert!(reply.contains("Rejected"), "{reply}");
        assert!(!server.state.join("guards.json").exists());
        assert_eq!(json(&server.rpc("guard.get", "{}"))["result"], defaults());
    }
}

#[test]
fn a_bad_setting_changes_nothing() {
    let server = Server::start("bad");
    let attached = server.rpc("view.attach", "{}");
    let saved = json!({"disk":"allow", "delete":"block", "push":"allow", "discard":"ask"});
    let reply = server.rpc(
        "guard.set",
        &view::params(&attached, &json!({"guards":saved}).to_string()),
    );
    assert_eq!(json(&reply)["result"], saved, "{reply}");
    let before = fs::read(server.state.join("guards.json")).unwrap();
    for rule in ["disk", "delete", "push", "discard"] {
        for value in [
            None,
            Some(json!("nope")),
            Some(Value::Null),
            Some(json!(true)),
        ] {
            let mut bad = saved.clone();
            if let Some(value) = value {
                bad[rule] = value;
            } else {
                bad.as_object_mut().unwrap().remove(rule);
            }
            let reply = server.rpc(
                "guard.set",
                &view::params(&attached, &json!({"guards":bad}).to_string()),
            );
            assert!(reply.contains("Invalid guards"), "{reply}");
            assert_eq!(json(&server.rpc("guard.get", "{}"))["result"], saved);
            assert_eq!(fs::read(server.state.join("guards.json")).unwrap(), before);
        }
    }
}

#[test]
fn settings_survive_a_restart() {
    let state = scratch("restart").join("state");
    let saved = json!({"disk":"ask", "delete":"allow", "push":"block", "discard":"allow"});
    {
        let server = Server::start_in("restart", &state);
        let attached = server.rpc("view.attach", "{}");
        let reply = server.rpc(
            "guard.set",
            &view::params(&attached, &json!({"guards":saved}).to_string()),
        );
        assert_eq!(json(&reply)["result"], saved, "{reply}");
        assert_eq!(
            fs::metadata(state.join("guards.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        fs::write(state.join("guards.json"), defaults().to_string()).unwrap();
        assert_eq!(json(&server.rpc("guard.get", "{}"))["result"], saved);
        fs::write(state.join("guards.json"), saved.to_string()).unwrap();
    }
    let server = Server::start_in("restart-again", &state);
    assert_eq!(json(&server.rpc("guard.get", "{}"))["result"], saved);
}

#[test]
fn a_damaged_value_is_that_rules_default() {
    for (name, body, expected) in [
        (
            "value",
            r#"{"push":"allow","disk":"nope"}"#,
            json!({"disk":"block","delete":"ask","push":"allow","discard":"ask"}),
        ),
        ("broken", "{", defaults()),
    ] {
        let state = scratch(name).join("state");
        fs::create_dir_all(&state).unwrap();
        fs::write(state.join("guards.json"), body).unwrap();
        let server = Server::start_in(name, &state);
        assert_eq!(json(&server.rpc("guard.get", "{}"))["result"], expected);
    }
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| panic!("{text}"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m68-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

struct Server {
    child: Child,
    socket: String,
    state: PathBuf,
}

impl Server {
    fn start(name: &str) -> Self {
        Self::start_in(name, &scratch(name).join("state"))
    }

    fn start_in(name: &str, state: &Path) -> Self {
        fs::create_dir_all(state).expect("state");
        let socket = format!(
            "{}/ptyra-m68-{name}-{}.sock",
            temp::dir().display(),
            std::process::id()
        );
        let _ = fs::remove_file(&socket);
        let mut child = Command::new(env!("CARGO_BIN_EXE_ptyra"))
            .arg("serve")
            .env("SHELL", "/bin/bash")
            .env("HOME", state.parent().unwrap())
            .env("PTYRA_SKIP_USER_RC", "1")
            .env("PTYRA_GRID_DIR", temp::dir())
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", state)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("serve");
        let mut first = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        wait_until(|| Path::new(&socket).exists(), "control socket", 15);
        Self {
            child,
            socket,
            state: state.to_path_buf(),
        }
    }

    fn rpc(&self, method: &str, params: &str) -> String {
        let authenticated;
        let params = if method == "view.attach" {
            authenticated = attach::params(&self.socket, params);
            &authenticated
        } else {
            params
        };
        let stream = UnixStream::connect(&self.socket).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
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
}

impl Drop for Server {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        let _ = self.child.wait();
    }
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str, secs: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(secs) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("{message}");
}

#[path = "support/view.rs"]
mod view;

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;
