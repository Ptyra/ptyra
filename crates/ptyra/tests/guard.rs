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

fn hook(agent: &str, event: Value, socket: &str, token: &str, dir: &Path) -> String {
    let config = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .args(["hooks", agent])
        .output()
        .unwrap();
    assert!(config.status.success());
    let config: Value = serde_json::from_slice(&config.stdout).unwrap();
    let group = config["hooks"]["PreToolUse"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| group["matcher"] == "Bash")
        .expect("shell guard group");
    let script = group["hooks"][0]["command"].as_str().unwrap();
    let mut child = Command::new("/bin/sh")
        .args(["-c", script])
        .current_dir(dir)
        .env("HOME", dir)
        .env("PTYRA_HOOK", env!("CARGO_BIN_EXE_ptyra"))
        .env("PTYRA_SOCKET", socket)
        .env("PTYRA_REPORT", token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(error) = child
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
    {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn shell_event(agent: &str, command: &str) -> Value {
    json!({"tool_name": if agent == "grok" {"run_terminal_command"} else {"Bash"},
        "tool_input":{"command":command}})
}

fn set_push(server: &Server, setting: &str) {
    let attached = server.rpc("view.attach", "{}");
    let mut guards = defaults();
    guards["push"] = json!(setting);
    let reply = server.rpc(
        "guard.set",
        &view::params(&attached, &json!({"guards":guards}).to_string()),
    );
    assert_eq!(json(&reply)["result"], guards);
}

#[test]
fn each_agent_gets_its_own_answer() {
    let server = Server::start("answers");
    for setting in ["block", "ask", "allow"] {
        set_push(&server, setting);
        for agent in ["claude", "codex", "grok"] {
            let out = hook(
                agent,
                shell_event(agent, "git push --force"),
                &server.socket,
                "test",
                &server.state,
            );
            if setting == "allow" {
                assert!(out.is_empty(), "{out}");
                continue;
            }
            let answer = json(&out);
            let output = &answer["hookSpecificOutput"];
            assert_eq!(output["hookEventName"], "PreToolUse");
            assert_eq!(
                output["permissionDecision"],
                if setting == "ask" && agent != "codex" {
                    "ask"
                } else {
                    "deny"
                }
            );
            let reason = output["permissionDecisionReason"].as_str().unwrap();
            assert!(
                reason.contains("Force push") && reason.contains("Settings, Guardrails"),
                "{reason}"
            );
        }
    }
}

#[test]
fn codex_is_told_it_cannot_ask() {
    let server = Server::start("cannot-ask");
    let out = hook(
        "codex",
        shell_event("codex", "git push --force"),
        &server.socket,
        "test",
        &server.state,
    );
    assert!(out.contains("Codex cannot ask here"), "{out}");
}

#[test]
fn only_the_shell_tool_is_checked() {
    let server = Server::start("write");
    for agent in ["claude", "codex", "grok"] {
        assert!(hook(
            agent,
            json!({"tool_name":"Write","tool_input":{"command":"git push --force"}}),
            &server.socket,
            "test",
            &server.state
        )
        .is_empty());
    }
}

/// Grok sends an empty folder when a call names none. The event's own folder is used then.
#[test]
fn an_empty_folder_falls_back_to_the_event() {
    let server = Server::start("folder");
    let project = server.state.parent().unwrap().join("code/project");
    fs::create_dir_all(project.join(".git")).unwrap();
    let elsewhere = server.state.to_str().unwrap();
    for (folder, asks) in [("", true), (elsewhere, false)] {
        let event = json!({"tool_name":"run_terminal_command", "cwd":project,
            "tool_input":{"command":"rm -rf .git", "cwd":folder}});
        let out = hook("grok", event, &server.socket, "test", &server.state);
        assert_eq!(!out.is_empty(), asks, "{folder:?}: {out}");
    }
}

#[test]
fn a_change_applies_to_the_next_command() {
    let server = Server::start("next");
    for setting in ["block", "allow", "ask"] {
        set_push(&server, setting);
        let out = hook(
            "claude",
            shell_event("claude", "git push --force"),
            &server.socket,
            "test",
            &server.state,
        );
        assert_eq!(out.is_empty(), setting == "allow");
    }
}

#[test]
fn a_typed_command_is_not_touched() {
    let server = Server::start("typed");
    set_push(&server, "block");
    let dir = server.state.parent().unwrap();
    let repo = dir.join("repo");
    let remote = dir.join("remote.git");
    let git = |cwd: &Path, args: &[&str]| {
        let out = Command::new("git")
            .current_dir(cwd)
            .env("HOME", dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git(dir, &["init", "--bare", remote.to_str().unwrap()]);
    git(dir, &["init", repo.to_str().unwrap()]);
    git(
        &repo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "fixture",
        ],
    );
    git(
        &repo,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    let attached = server.rpc("view.attach", "{}");
    let ready = server.rpc("pane.wait_for", r#"{"until":"prompt","timeout":5000}"#);
    assert!(ready.contains("\"ready\":true"), "{ready}");
    let marker = dir.join("pushed");
    let command = format!(
        "cd '{}' && git push --force origin HEAD:refs/heads/test && printf done > '{}'\n",
        repo.display(),
        marker.display()
    );
    let reply = server.rpc(
        "view.input",
        &view::params(&attached, &json!({"keys":command}).to_string()),
    );
    assert!(json(&reply).get("result").is_some(), "{reply}");
    wait_until(|| marker.exists(), "typed push", 10);
    assert_eq!(
        git(&repo, &["rev-parse", "HEAD"]),
        git(&remote, &["rev-parse", "refs/heads/test"])
    );
}

#[test]
fn no_command_text_is_saved() {
    fn check(dir: &Path) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                check(&path);
            } else {
                assert!(
                    !fs::read(&path)
                        .unwrap()
                        .windows(b"guard-marker-7291345".len())
                        .any(|w| w == b"guard-marker-7291345"),
                    "{}",
                    path.display()
                );
            }
        }
    }
    let server = Server::start("private");
    let out = hook(
        "claude",
        shell_event("claude", "git push --force origin guard-marker-7291345"),
        &server.socket,
        "test",
        &server.state,
    );
    assert!(!out.is_empty());
    check(&server.state);
}

#[test]
fn a_harmless_command_asks_the_server_nothing() {
    let dir = scratch("harmless");
    let socket = dir.join("test.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    assert!(hook(
        "claude",
        shell_event("claude", "git status"),
        socket.to_str().unwrap(),
        "test",
        &dir
    )
    .is_empty());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn a_missing_or_silent_server_lets_it_run() {
    let dir = scratch("missing");
    let socket = dir.join("test.sock");
    for token in ["", "test"] {
        let start = Instant::now();
        assert!(hook(
            "claude",
            shell_event("claude", "git push --force"),
            socket.to_str().unwrap(),
            token,
            &dir
        )
        .is_empty());
        assert!(start.elapsed() < Duration::from_secs(2));
    }
    for reply in [None, Some("not json\n"), Some("{\"error\":\"broken\"}\n")] {
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            assert_eq!(json(&line)["method"], "guard.get");
            assert_eq!(json(&line)["params"], json!({}));
            if let Some(reply) = reply {
                stream.write_all(reply.as_bytes()).unwrap();
            } else {
                thread::sleep(Duration::from_millis(1500));
            }
        });
        let start = Instant::now();
        assert!(hook(
            "claude",
            shell_event("claude", "git push --force"),
            socket.to_str().unwrap(),
            "test",
            &dir
        )
        .is_empty());
        assert!(start.elapsed() < Duration::from_secs(2));
        worker.join().unwrap();
        fs::remove_file(&socket).unwrap();
    }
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
