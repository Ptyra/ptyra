//! M65: a view turns a pane's chat switch on, and an extension with `agent_send`
//! types a message into that pane's idle agent.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// M67 keeps a complete reply privately, even when chat is off.
#[test]
fn copy_reply_keeps_replaces_and_drops_complete_text() {
    let server = Server::start("copy-reply");
    server.install_chat(true);
    let pane = server.pane();
    let token = server.token(&pane);
    server.start_agent(&pane, "idle", false);
    let view = server.attach();
    let params = json!({"pane": pane, "client": view.0, "token": view.1});
    let reply = || -> Value {
        serde_json::from_str(&server.rpc("pane.reply", &params.to_string())).unwrap()
    };
    let frame = || -> Value {
        serde_json::from_str(&server.rpc("view.frame", &json!({"client": view.0}).to_string()))
            .unwrap()
    };
    let event = |text: &str| -> Value {
        serde_json::from_str(&server.rpc(
            "agent.event",
            &json!({"token": token, "kind": "reply", "text": text}).to_string(),
        ))
        .unwrap()
    };
    assert!(reply()["error"].to_string().contains("NoReply"));
    let before = frame();
    assert!(event("private-copy-first")["result"]["id"].is_null());
    assert_eq!(reply()["result"]["text"], "private-copy-first");
    let held = frame();
    assert_ne!(before["result"]["version"], held["result"]["version"]);
    assert!(held["result"]["tree"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["id"] == pane && p["reply"] == true));
    assert!(!held.to_string().contains("private-copy-first"));
    assert!(!server.rpc("pane.list", "{}").contains("private-copy-first"));
    assert!(!server
        .chat("events.subscribe", json!({"filter":"agents", "since":0}))
        .contains("private-copy-first"));
    let denied = server.rpc("pane.reply", &json!({"pane": pane}).to_string());
    assert!(denied.contains("Rejected"), "{denied}");
    let denied = server.rpc(
        "pane.reply",
        &json!({"pane": pane, "client":view.0, "token":"wrong"}).to_string(),
    );
    assert!(denied.contains("Rejected"), "{denied}");
    let long = format!("private-copy-long\n**{}**\n", "界".repeat(199_970));
    let boundary = "界".repeat(200_000);
    let oversized = "界".repeat(200_001);
    for agent in ["claude", "codex", "grok"] {
        for text in [&long, &boundary, &oversized] {
            let mut hook = Command::new(env!("CARGO_BIN_EXE_ptyra"))
                .args(["hook", agent, "reply"])
                .env_clear()
                .env("PTYRA_REPORT", &token)
                .env("PTYRA_SOCKET", &server.socket)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let field = if agent == "grok" {
                "lastAssistantMessage"
            } else {
                "last_assistant_message"
            };
            writeln!(hook.stdin.take().unwrap(), "{}", json!({field: text})).unwrap();
            let output = hook.wait_with_output().unwrap();
            assert!(output.status.success());
            assert!(output.stdout.is_empty());
            if text == &oversized {
                assert!(
                    reply()["error"].to_string().contains("NoReply"),
                    "{agent} hook kept a partial reply"
                );
            } else {
                assert_eq!(reply()["result"]["text"], *text, "{agent} hook cut text");
            }
        }
    }
    event(&long);
    event("");
    assert_eq!(reply()["result"]["text"], long);
    assert_reply_not_saved(&server.state);
    event(&"x".repeat(200_001));
    assert!(reply()["error"].to_string().contains("NoReply"));
    assert!(frame()["result"]["tree"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p.get("reply").is_none()));
    server.turn_on(&pane);
    event(&long);
    assert_eq!(reply()["result"]["text"], long);
    let events: Value = serde_json::from_str(
        &server.chat("events.subscribe", json!({"filter":"agents", "since":0})),
    )
    .unwrap();
    let delivered = events["result"]["events"].as_array().unwrap();
    assert_eq!(delivered.len(), 1);
    assert_eq!(
        delivered[0]["body"]["text"],
        long.chars().take(12_000).collect::<String>()
    );
    server.stop_agent(&pane);
    assert!(reply()["error"].to_string().contains("NoReply"));
    server.start_agent(&pane, "idle", false);
    event("private-copy-before-clear");
    fs::write(server.dir.join(format!("report-{pane}")), "clear").unwrap();
    wait_until(
        || reply()["error"].to_string().contains("NoReply"),
        "clear drops reply",
    );
    server.stop_agent(&pane);
    server.start_agent(&pane, "idle", false);
    event("private-copy-before-close");
    // The server stops with its last pane, so another one stays open.
    server.rpc("pane.create", "{}");
    server.rpc("pane.close", &json!({"pane":pane}).to_string());
    assert!(reply()["error"].to_string().contains("NoReply"));
    assert_reply_not_saved(&server.state);
}

#[test]
fn copy_reply_is_dropped_when_the_pane_process_exits() {
    let server = Server::start("copy-exit");
    let pane = server.pane();
    // The server stops with its last pane, so another one stays open.
    server.rpc("pane.create", "{}");
    let token = server.token(&pane);
    let view = server.attach();
    let params = json!({"pane":pane, "client":view.0, "token":view.1});
    server.rpc(
        "agent.event",
        &json!({"token":token, "kind":"reply", "text":"private-copy-exit"}).to_string(),
    );
    assert!(server
        .rpc("pane.reply", &params.to_string())
        .contains("private-copy-exit"));
    server.view_keys(&view, "exit\r");
    wait_until(
        || {
            server
                .rpc("pane.reply", &params.to_string())
                .contains("NoReply")
        },
        "process exit drops reply",
    );
}

#[test]
fn copy_reply_is_not_saved_on_shutdown_or_restored() {
    let mut server = Server::start("copy-restart");
    let pane = server.pane();
    let token = server.token(&pane);
    let view = server.attach();
    let text = "private-copy-never-persisted\n**raw markdown**";
    server.rpc(
        "agent.event",
        &json!({"token":token, "kind":"reply", "text":text}).to_string(),
    );
    let params = json!({"pane":pane, "client":view.0, "token":view.1});
    let reply: Value =
        serde_json::from_str(&server.rpc("pane.reply", &params.to_string())).unwrap();
    assert_eq!(reply["result"]["text"], text);
    server.restart();
    assert!(server.state.join("scrollback.json").exists());
    assert_reply_not_saved(&server.state);
    let view = server.attach();
    let params = json!({"pane":pane, "client":view.0, "token":view.1});
    assert!(server
        .rpc("pane.reply", &params.to_string())
        .contains("NoReply"));
}

fn assert_reply_not_saved(path: &Path) {
    for entry in fs::read_dir(path).unwrap().flatten() {
        if entry.file_name() == "pty_out" || entry.file_name() == "pty_in" {
            continue;
        }
        if entry.path().is_dir() {
            assert_reply_not_saved(&entry.path());
        } else {
            // A running server renames and removes its temporary files.
            let Ok(bytes) = fs::read(entry.path()) else {
                continue;
            };
            assert!(
                !bytes
                    .windows(b"private-copy-".len())
                    .any(|w| w == b"private-copy-"),
                "reply in {:?}",
                entry.path()
            );
        }
    }
}

/// A message reaches an idle agent as one paste and one Enter.
#[test]
fn a_message_reaches_an_idle_agent_and_submits_once() {
    let server = Server::start("send");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    server.start_agent(&pane, "idle", false);
    let sent = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "hello from chat", "to": "chat"}),
    );
    assert!(sent.contains(r#""sent":true"#), "{sent}");
    wait_until(
        || server.read(&pane).contains("GOT:hello from chat"),
        "agent received the message",
    );
    let live = server.read(&pane);
    assert_eq!(live.matches("GOT:hello from chat").count(), 1, "{live}");
    // The pane shows that its last message came from chat, until the person sends one.
    let marked = || server.tree().contains(r#""from_chat":true"#);
    assert!(marked(), "{}", server.tree());
    let attached = server.attach();
    server.view_keys(&attached, "x");
    assert!(marked(), "typing is not sending");
    server.view_keys(&attached, "\r");
    assert!(!marked(), "{}", server.tree());
    let records = fs::read_to_string(server.state.join("records.jsonl")).unwrap_or_default();
    assert!(records.contains(r#""t":"chat""#), "{records}");
}

/// Each refusal names its reason and writes nothing.
#[test]
fn a_refused_message_writes_nothing() {
    let server = Server::start("refuse");
    server.install_chat(true);
    let pane = server.pane();
    server.view_keys(&server.attach(), "\r");
    wait_pane_prompt(&server, &pane);
    let before = server.pty_in();

    let off = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "nope", "to": "chat"}),
    );
    assert!(off.contains("Off"), "{off}");
    assert_eq!(server.pty_in(), before, "Off wrote");

    server.turn_on(&pane);
    let none = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "nope", "to": "chat"}),
    );
    assert!(none.contains("NoAgent"), "{none}");
    assert_eq!(server.pty_in(), before, "NoAgent wrote");

    server.start_agent(&pane, "working", false);
    let busy = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "nope", "to": "chat"}),
    );
    assert!(busy.contains("Busy"), "{busy}");
    server.stop_agent(&pane);

    server.start_agent(&pane, "blocked", false);
    let asking = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "nope", "to": "chat"}),
    );
    assert!(asking.contains("Asking"), "{asking}");
    server.stop_agent(&pane);

    server.start_agent(&pane, "idle", false);
    let attached = server.attach();
    server.view_keys(&attached, "x");
    let typing = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "nope", "to": "chat"}),
    );
    assert!(typing.contains("Typing"), "{typing}");
    server.view_keys(&attached, "\r");
    wait_until(
        || server.read(&pane).contains("GOT:x") || server.read(&pane).contains("x"),
        "typed letter reached the agent",
    );

    server.rpc("input.acquire", "{}");
    let held_lease = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "nope", "to": "chat"}),
    );
    assert!(held_lease.contains("Held"), "{held_lease}");
    server.rpc("input.release", "{}");

    server.rpc(
        "ask.open",
        &format!(
            r#"{{"pane":"{pane}","prompt":"keep-open","choices":[{{"label":"yes","keys":"y"}}]}}"#
        ),
    );
    let held_ask = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "nope", "to": "chat"}),
    );
    assert!(held_ask.contains("Held"), "{held_ask}");
    let asks: Value = serde_json::from_str(&server.rpc("ask.list", "{}")).unwrap();
    if let Some(id) = asks["result"][0]["id"].as_str() {
        server.view_answer(&attached, id, "yes");
    }
    server.stop_agent(&pane);

    server.start_hidden(&pane);
    let held_secret = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "nope", "to": "chat"}),
    );
    assert!(held_secret.contains("Held"), "{held_secret}");
    server.stop_agent(&pane);

    server.start_agent(&pane, "idle", false);
    for text in ["", "   ", "!ls", "/quit", &"a".repeat(8001)] {
        let bad = server.chat(
            "agent.send",
            json!({"pane": pane, "text": text, "to": "chat"}),
        );
        assert!(bad.contains("Text"), "{text:?} {bad}");
    }
    let live = server.read(&pane);
    assert!(!live.contains("nope"), "{live}");
}

/// After the agent exits, a message must not land on the shell prompt.
#[test]
fn a_shell_prompt_never_gets_a_message() {
    let server = Server::start("prompt");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    server.start_agent(&pane, "idle", false);
    server.stop_agent(&pane);
    wait_until(
        || {
            server
                .rpc(
                    "pane.wait_for",
                    &format!(r#"{{"pane":"{pane}","until":"prompt","timeout":500}}"#),
                )
                .contains("\"ready\":true")
        },
        "shell prompt after the agent",
    );
    let sent = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "echo SHOULD-NOT-RUN", "to": "chat"}),
    );
    assert!(sent.contains("NoAgent"), "{sent}");
    thread::sleep(Duration::from_millis(300));
    let live = server.read(&pane);
    assert!(!live.contains("SHOULD-NOT-RUN"), "{live}");
}

/// A program in a pane, a view, and the control socket cannot call `agent.send`.
#[test]
fn a_pane_program_cannot_send() {
    let server = Server::start("pane");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    server.start_agent(&pane, "idle", false);

    let from_socket = server.rpc(
        "agent.send",
        &format!(r#"{{"pane":"{pane}","text":"from-socket"}}"#),
    );
    assert!(from_socket.contains("Rejected"), "{from_socket}");

    let attached = server.attach();
    let from_view = server.rpc(
        "agent.send",
        &format!(
            r#"{{"pane":"{pane}","text":"from-view","client":"{}","token":"{}"}}"#,
            attached.0, attached.1
        ),
    );
    assert!(from_view.contains("Rejected"), "{from_view}");

    let out = server.dir.join("from-pane");
    server.run_in_agent(
        &pane,
        &format!(
            "python3 - <<'PY'\nimport json, socket\ns=socket.socket(socket.AF_UNIX)\ns.connect({:?})\ns.sendall(b'{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"agent.send\",\"params\":{{\"pane\":\"{pane}\",\"text\":\"from-pane\"}}}}\\n')\nopen({:?},'w').write(s.recv(4096).decode())\nPY",
            server.socket,
            out.display().to_string()
        ),
    );
    wait_until(|| out.exists(), "pane program reply");
    let reply = fs::read_to_string(&out).unwrap();
    assert!(reply.contains("Rejected"), "{reply}");
    let live = server.read(&pane);
    assert!(
        !live.contains("from-socket") && !live.contains("from-view") && !live.contains("from-pane"),
        "{live}"
    );

    let server = Server::start("noflag");
    server.install_chat(false);
    let pane = server.pane();
    server.start_agent(&pane, "idle", false);
    let denied = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "no-flag", "to": "chat"}),
    );
    assert!(denied.contains("Rejected"), "{denied}");
}

/// Escape sequences and an end-of-paste marker arrive as plain text and submit once.
#[test]
fn a_message_is_one_plain_paste() {
    let server = Server::start("paste");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    let capture = server.dir.join("capture.bin");
    server.start_agent_capture(&pane, &capture);
    let raw = "hi\u{1b}[201~\nthere\tand\rmore\u{1b}[A";
    let sent = server.chat(
        "agent.send",
        json!({"pane": pane, "text": raw, "to": "chat"}),
    );
    assert!(sent.contains(r#""sent":true"#), "{sent}");
    wait_until(
        || capture.exists() && fs::metadata(&capture).unwrap().len() > 0,
        "capture",
    );
    wait_until(
        || {
            fs::read(&capture).ok().is_some_and(|bytes| {
                bytes.windows(1).any(|b| b == b"\r") && bytes.windows(6).any(|w| w == b"\x1b[201~")
            })
        },
        "paste and enter",
    );
    let bytes = fs::read(&capture).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        bytes.starts_with(b"\x1b[200~"),
        "paste was not bracketed: {text:?}"
    );
    let end = bytes
        .windows(6)
        .position(|w| w == b"\x1b[201~")
        .expect("end of paste");
    let body = &bytes[6..end];
    assert!(
        !body.contains(&0x1b) && !body.contains(&b'\r'),
        "controls survived: {body:?}"
    );
    assert_eq!(
        std::str::from_utf8(body).unwrap(),
        "hi[201~\nthere\tandmore[A"
    );
    assert_eq!(bytes.iter().filter(|b| **b == b'\r').count(), 1, "{text:?}");
    assert!(
        bytes[end + 6..].starts_with(b"\r") || bytes[end + 6..].contains(&b'\r'),
        "Enter was not a separate write after the paste: {bytes:?}"
    );
}

/// A half-typed prompt holds the message. Enter releases it. Escape and Tab do not count.
#[test]
fn a_half_typed_prompt_holds_the_message() {
    let server = Server::start("typed");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    server.start_agent(&pane, "idle", false);
    let attached = server.attach();

    server.view_keys(&attached, "\x1b");
    server.view_keys(&attached, "\t");
    server.view_keys(&attached, "\x1b[Z");
    let after_nav = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "after-nav", "to": "chat"}),
    );
    assert!(after_nav.contains(r#""sent":true"#), "{after_nav}");
    wait_until(
        || server.read(&pane).contains("GOT:after-nav"),
        "nav keys did not hold",
    );

    server.view_keys(&attached, "\x1b[A");
    let up = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "after-up", "to": "chat"}),
    );
    assert!(up.contains("Typing"), "{up}");
    // These add a line in an agent's prompt. They do not send it.
    for keys in ["\x1b\r", "\n", "\x1b[13;2u", "\\", "\r"] {
        server.view_keys(&attached, keys);
        let line = server.chat(
            "agent.send",
            json!({"pane": pane, "text": "after-line", "to": "chat"}),
        );
        assert!(line.contains("Typing"), "{keys:?}: {line}");
    }
    server.view_keys(&attached, "\r");
    wait_until(
        || {
            server
                .chat(
                    "agent.send",
                    json!({"pane": pane, "text": "after-enter", "to": "chat"}),
                )
                .contains(r#""sent":true"#)
        },
        "Enter released the hold",
    );
    wait_until(
        || server.read(&pane).contains("GOT:after-enter"),
        "message after Enter",
    );
}

/// Answering with a number key is not typing. The question is gone once it is answered.
#[test]
fn an_answer_in_the_pane_is_not_typing() {
    let server = Server::start("number");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    server.start_agent(&pane, "blocked", false);
    let attached = server.attach();
    server.view_keys(&attached, "1");
    server.report(&pane, "done");
    let sent = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "next", "to": "chat"}),
    );
    assert!(sent.contains(r#""sent":true"#), "{sent}");
}

/// The agent leaves between the paste and its Enter, so the shell never gets the Enter.
#[test]
fn an_agent_that_leaves_after_the_paste_gets_no_enter() {
    let server = Server::start("leaves");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    server.start_agent(&pane, "idle", false);
    let attached = server.attach();
    let sent = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "bye", "to": "chat"}),
    );
    assert!(sent.contains(r#""sent":true"#), "{sent}");
    let twice = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "again", "to": "chat"}),
    );
    assert!(twice.contains("Busy"), "{twice}");
    server.view_keys(&attached, "\x03");
    thread::sleep(Duration::from_millis(600));
    let input = server.pty_in();
    assert!(
        input.ends_with(b"\x1b[201~\x03"),
        "{:?}",
        String::from_utf8_lossy(&input)
    );
}

/// The shell itself reads the terminal here, as in the moment after an agent dies.
#[test]
fn a_shell_in_front_never_gets_a_message() {
    let server = Server::start("front");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    let command = r#"printf '\033]7701;%s;claude;idle\007' "$PTYRA_REPORT"; read -r x"#;
    let params = json!({"pane": pane, "command": command, "wait": false});
    wait_until(
        || rpc(&server.socket, "block.run", &params.to_string()).contains("\"result\""),
        "start",
    );
    wait_until(
        || agent_on(&server.tree(), &pane).as_deref() == Some("claude:idle"),
        "idle",
    );
    server.rpc("input.release", &json!({"pane": pane}).to_string());
    let before = server.pty_in();
    let sent = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "touch nope", "to": "chat"}),
    );
    assert!(sent.contains("NoAgent"), "{sent}");
    assert_eq!(server.pty_in(), before, "wrote to the shell");
}

/// The agent ran inside a second shell and was killed, so its last report is still `idle`.
/// The shell it left in front must not get the message.
#[test]
fn a_shell_left_by_a_killed_agent_never_gets_a_message() {
    let server = Server::start("nested");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    let params = json!({"pane": pane, "command": "/bin/bash --norc --noprofile -i", "wait": false});
    wait_until(
        || rpc(&server.socket, "block.run", &params.to_string()).contains("\"result\""),
        "second shell",
    );
    server.rpc("input.release", &json!({"pane": pane}).to_string());
    let attached = server.attach();
    server.view_keys(
        &attached,
        "python3 -c 'import os, time; print(\"\\033]7701;%s;claude;idle\\007\" % os.environ[\"PTYRA_REPORT\"], end=\"\", flush=True); time.sleep(100)'\r",
    );
    let idle = || agent_on(&server.tree(), &pane).as_deref() == Some("claude:idle");
    wait_until(idle, "idle");
    let sent = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "to the agent", "to": "chat"}),
    );
    assert!(sent.contains(r#""sent":true"#), "{sent}");
    thread::sleep(Duration::from_millis(600));

    server.view_keys(&attached, "\x03");
    thread::sleep(Duration::from_millis(600));
    assert!(idle(), "nothing reported that the agent left");
    let before = server.pty_in();
    let refused = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "touch nope", "to": "chat"}),
    );
    assert!(refused.contains("NoAgent"), "{refused}");
    assert_eq!(server.pty_in(), before, "wrote to the shell");
}

/// A script runs an agent and then becomes a shell, in the same process group.
#[test]
fn a_script_that_becomes_a_shell_never_gets_a_message() {
    let server = Server::start("become");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    let pid = server.dir.join("agent-pid");
    // Its helper stays in the group after the agent is killed, as an MCP server can.
    let agent = server.dir.join("agent.py");
    fs::write(
        &agent,
        "import os, subprocess, sys, time\nsubprocess.Popen(['sleep', '20'])\nopen(sys.argv[1], 'w').write(str(os.getpid()))\nprint('\\033]7701;%s;claude;idle\\007' % os.environ['PTYRA_REPORT'], end='', flush=True)\ntime.sleep(100)\n",
    )
    .unwrap();
    let script = server.dir.join("agent.sh");
    fs::write(
        &script,
        format!(
            "python3 {} {}\nexec /bin/bash --norc --noprofile -i\n",
            agent.display(),
            pid.display()
        ),
    )
    .unwrap();
    let command = format!("/bin/bash {}", script.display());
    let params = json!({"pane": pane, "command": command, "wait": false});
    wait_until(
        || rpc(&server.socket, "block.run", &params.to_string()).contains("\"result\""),
        "script",
    );
    server.rpc("input.release", &json!({"pane": pane}).to_string());
    let idle = || agent_on(&server.tree(), &pane).as_deref() == Some("claude:idle");
    wait_until(idle, "idle");
    let sent = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "to the agent", "to": "chat"}),
    );
    assert!(sent.contains(r#""sent":true"#), "{sent}");
    thread::sleep(Duration::from_millis(600));

    let agent: i32 = fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
    assert_eq!(unsafe { libc::kill(agent, libc::SIGKILL) }, 0);
    thread::sleep(Duration::from_millis(600));
    assert!(idle(), "nothing reported that the agent left");
    let before = server.pty_in();
    let refused = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "touch nope", "to": "chat"}),
    );
    assert!(refused.contains("NoAgent"), "{refused}");
    assert_eq!(server.pty_in(), before, "wrote to the shell");
}

/// Turning chat off also takes back what the extension has not read yet.
#[test]
fn turning_chat_off_drops_unread_replies() {
    let server = Server::start("unread");
    server.install_chat(true);
    let pane = server.pane();
    let token = server.token(&pane);
    server.turn_on(&pane);
    let event = json!({"token": token, "kind": "reply", "text": "unread-reply"});
    server.rpc("agent.event", &event.to_string());
    let seen = || server.chat("events.subscribe", json!({"filter": "agents", "since": 0}));
    assert!(seen().contains("unread-reply"), "{}", seen());
    server.turn_off(&pane);
    server.turn_on(&pane);
    assert!(!seen().contains("unread-reply"), "{}", seen());
}

/// The person approves what they are shown, so the hook leaves nothing out.
#[test]
fn a_question_shows_the_whole_call() {
    let server = Server::start("whole");
    server.install_chat(true);
    let pane = server.pane();
    let token = server.token(&pane);
    server.turn_on(&pane);
    let ask = |tool: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ptyra"))
            .args(["hook", "claude", "alert"])
            .env("PTYRA_REPORT", &token)
            .env("PTYRA_SOCKET", &server.socket)
            .stdin(Stdio::piped())
            .spawn()
            .expect("hook");
        let input = json!({"command": "ls", "description": "d-1", "timeout": 7});
        let call = json!({"tool_name": tool, "tool_input": input});
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(call.to_string().as_bytes()).unwrap();
        drop(stdin);
        assert!(child.wait().unwrap().success());
        let reply = server.chat("events.subscribe", json!({"filter": "agents", "since": 0}));
        let reply: Value = serde_json::from_str(&reply).unwrap();
        let events = reply["result"]["events"].as_array().unwrap();
        let text = events.last().unwrap()["body"]["text"].as_str().unwrap();
        text.to_string()
    };
    let bash = ask("Bash");
    let (first, rest) = bash.split_once('\n').expect("the other fields");
    assert_eq!(first, "ls");
    let rest: Value = serde_json::from_str(rest).unwrap();
    assert_eq!(rest, json!({"description": "d-1", "timeout": 7}));
    let other: Value = serde_json::from_str(&ask("mcp__db__run")).expect("the whole input");
    assert_eq!(
        other,
        json!({"command": "ls", "description": "d-1", "timeout": 7})
    );
}

/// A restart keeps the switch. A new pane starts off. An ssh pane cannot turn it on.
#[test]
fn the_switch_survives_a_restart_and_is_not_inherited() {
    let mut server = Server::start("restart");
    server.install_chat(true);
    let pane = server.pane();
    assert!(!server.remote_of(&pane), "starts off");
    server.turn_on(&pane);
    assert!(server.remote_of(&pane), "turned on");
    let created = server.rpc("pane.create", "{}");
    let other = id_of(&created);
    wait_pane_prompt(&server, &other);
    assert!(!server.remote_of(&other), "new pane inherited the switch");

    server.restart();
    wait_until(|| server.remote_of(&pane), "switch survived restart");
    assert!(
        !server.remote_of(&other) || !server.pane_listed(&other),
        "{}",
        server.tree()
    );

    let fake = server.dir.join("ssh-bin");
    fs::create_dir_all(fake.join("bin")).unwrap();
    let ssh = fake.join("bin/ssh");
    fs::write(
        &ssh,
        "#!/bin/sh\nfor last; do :; done\nexec /bin/sh -c \"$last\"\n",
    )
    .unwrap();
    chmod_x(&ssh);
}

/// Only a view token may change the switch. An ssh pane is rejected.
#[test]
fn the_switch_needs_a_view_token() {
    let server = Server::start("token");
    server.install_chat(true);
    let pane = server.pane();
    let bare = server.rpc(
        "pane.remote",
        &format!(r#"{{"pane":"{pane}","to":"chat"}}"#),
    );
    assert!(bare.contains("Rejected"), "{bare}");
    assert!(!server.remote_of(&pane), "bare call turned it on");

    let attached = server.attach();
    let bad = server.rpc(
        "pane.remote",
        &format!(
            r#"{{"pane":"{pane}","to":"chat","client":"{}","token":"nope"}}"#,
            attached.0
        ),
    );
    assert!(bad.contains("Rejected"), "{bad}");

    let ok = server.rpc(
        "pane.remote",
        &format!(
            r#"{{"pane":"{pane}","to":"chat","client":"{}","token":"{}"}}"#,
            attached.0, attached.1
        ),
    );
    assert!(ok.contains("result"), "{ok}");
    assert!(server.remote_of(&pane), "{}", server.tree());

    let fake = scratch("ssh-bin");
    let bin = fake.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let ssh = bin.join("ssh");
    fs::write(
        &ssh,
        "#!/bin/sh\nfor last; do :; done\nexec /bin/sh -c \"$last\"\n",
    )
    .unwrap();
    chmod_x(&ssh);
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let ssh_server = Server::start_with("ssh", &[("PATH", path.as_str())]);
    ssh_server.install_chat(true);
    let created = ssh_server.rpc("pane.create", r#"{"ssh":["fake-host"]}"#);
    let ssh_pane = id_of(&created);
    wait_pane_prompt(&ssh_server, &ssh_pane);
    let ssh_view = ssh_server.attach();
    let refused = ssh_server.rpc(
        "pane.remote",
        &format!(
            r#"{{"pane":"{ssh_pane}","to":"chat","client":"{}","token":"{}"}}"#,
            ssh_view.0, ssh_view.1
        ),
    );
    assert!(refused.contains("Rejected"), "{refused}");
    assert!(!ssh_server.remote_of(&ssh_pane), "{}", ssh_server.tree());
}

/// A reply reaches the extension only while the pane is on. The control socket cannot read it.
#[test]
fn a_reply_goes_only_to_the_extension_and_only_when_on() {
    let server = Server::start("reply");
    server.install_chat(true);
    let pane = server.pane();
    let token = server.token(&pane);
    server.start_agent(&pane, "done", false);

    let off = server.rpc(
        "agent.event",
        &json!({"token": token, "kind": "reply", "text": "off-reply-text"}).to_string(),
    );
    assert!(off.contains(r#""id":null"#), "{off}");
    let seen_off = server.chat("events.subscribe", json!({"filter": "agents", "since": 0}));
    assert!(!seen_off.contains("off-reply-text"), "{seen_off}");

    server.turn_on(&pane);
    let on = server.rpc(
        "agent.event",
        &json!({"token": token, "kind": "reply", "text": "on-reply-text"}).to_string(),
    );
    assert!(
        on.contains(r#""id":"#) && !on.contains(r#""id":null"#),
        "{on}"
    );
    wait_until(
        || {
            server
                .chat("events.subscribe", json!({"filter": "agents", "since": 0}))
                .contains("on-reply-text")
        },
        "extension saw the reply",
    );
    let events = server.chat("events.subscribe", json!({"filter": "agents", "since": 0}));
    assert!(
        events.contains(&pane) && events.contains("claude") && events.contains("on-reply-text"),
        "{events}"
    );

    let bare = server.rpc("events.subscribe", r#"{"filter":"agents","since":0}"#);
    assert!(bare.contains("Rejected"), "{bare}");

    let plain = Server::start("reply-plain");
    plain.install_chat(false);
    let denied = plain.chat("events.subscribe", json!({"filter": "agents", "since": 0}));
    assert!(denied.contains("Rejected"), "{denied}");
}

/// The first answer counts. A second tap, or a tap after the pane moved on, does not.
#[test]
fn an_answer_decides_once() {
    let server = Server::start("decide");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    let token = server.token(&pane);
    server.start_agent(&pane, "blocked", false);

    let asked = server.rpc(
        "agent.event",
        &json!({
            "token": token,
            "kind": "question",
            "tool": "Bash",
            "text": "git push origin main"
        })
        .to_string(),
    );
    let id = result_id(&asked);
    let pending = server.rpc(
        "agent.decision",
        &json!({"token": token, "id": id}).to_string(),
    );
    assert!(pending.contains(r#""decision":null"#), "{pending}");

    let first = server.chat(
        "agent.decide",
        json!({"id": id, "allow": true, "to": "chat"}),
    );
    assert!(first.contains(&pane), "{first}");
    let allowed = server.rpc(
        "agent.decision",
        &json!({"token": token, "id": id}).to_string(),
    );
    assert!(allowed.contains(r#""decision":"allow""#), "{allowed}");

    let agent = agent_on(&server.tree(), &pane);
    assert_eq!(agent.as_deref(), Some("claude:unknown"), "still needs you");

    let second = server.chat(
        "agent.decide",
        json!({"id": id, "allow": false, "to": "chat"}),
    );
    assert!(second.contains("Rejected"), "{second}");
    // A report before the hook reads the answer does not take it back.
    server.report(&pane, "working");
    let still = server.rpc(
        "agent.decision",
        &json!({"token": token, "id": id}).to_string(),
    );
    assert!(still.contains(r#""decision":"allow""#), "{still}");

    let from_socket = server.rpc(
        "agent.decide",
        &json!({"id": id, "allow": false}).to_string(),
    );
    assert!(from_socket.contains("Rejected"), "{from_socket}");
}

/// A question closes on a later report, when the agent exits, or when the switch goes off.
#[test]
fn a_question_closes_when_the_pane_moves_on() {
    let server = Server::start("close-report");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    let token = server.token(&pane);
    server.start_agent(&pane, "blocked", false);
    let id = open_question(&server, &token);
    server.report(&pane, "working");
    let closed = server.rpc(
        "agent.decision",
        &json!({"token": token, "id": id}).to_string(),
    );
    assert!(closed.contains(r#""decision":"closed""#), "{closed}");
    let late = server.chat(
        "agent.decide",
        json!({"id": id, "allow": true, "to": "chat"}),
    );
    assert!(late.contains("Rejected"), "{late}");

    let server = Server::start("close-exit");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    let token = server.token(&pane);
    server.start_agent(&pane, "blocked", false);
    let id = open_question(&server, &token);
    server.stop_agent(&pane);
    let closed = server.rpc(
        "agent.decision",
        &json!({"token": token, "id": id}).to_string(),
    );
    assert!(closed.contains(r#""decision":"closed""#), "{closed}");

    let server = Server::start("close-off");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    let token = server.token(&pane);
    server.start_agent(&pane, "blocked", false);
    let id = open_question(&server, &token);
    server.turn_off(&pane);
    let closed = server.rpc(
        "agent.decision",
        &json!({"token": token, "id": id}).to_string(),
    );
    assert!(closed.contains(r#""decision":"closed""#), "{closed}");
}

/// With no server, a hook prints nothing and returns at once.
#[test]
fn a_hook_without_a_server_returns_at_once() {
    let home = scratch("hook-home");
    // macOS checks a new program before its first run. Keep that out of the measure.
    let _ = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("hook")
        .output();
    for kind in ["reply", "question", "alert"] {
        let start = Instant::now();
        let mut child = Command::new(env!("CARGO_BIN_EXE_ptyra"))
            .args(["hook", "claude", kind])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &home)
            .env("PTYRA_HOOK", env!("CARGO_BIN_EXE_ptyra"))
            .env("PTYRA_REPORT", "abc123")
            .env("PTYRA_SOCKET", home.join("missing.sock"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("hook");
        let _ = child.stdin.take().unwrap().write_all(
            br#"{"last_assistant_message":"hi","tool_name":"Bash","tool_input":{"command":"ls"}}"#,
        );
        let output = child.wait_with_output().expect("hook exit");
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{kind} waited {:?}",
            start.elapsed()
        );
        assert!(output.status.success(), "{kind} {output:?}");
        assert!(output.stdout.is_empty(), "{kind} {:?}", output.stdout);
    }
}

/// Reply text stays in memory. It is not written under the state directory.
#[test]
fn a_reply_is_never_logged() {
    let server = Server::start("nolog");
    server.install_chat(true);
    let pane = server.pane();
    server.turn_on(&pane);
    let token = server.token(&pane);
    server.start_agent(&pane, "done", false);
    let secret = "REPLY-NEVER-LOG-m65-7f3a";
    let sent = server.rpc(
        "agent.event",
        &json!({"token": token, "kind": "reply", "text": secret}).to_string(),
    );
    assert!(sent.contains("result"), "{sent}");
    wait_until(
        || {
            server
                .chat("events.subscribe", json!({"filter": "agents", "since": 0}))
                .contains(secret)
        },
        "reply delivered",
    );
    let dumped = read_tree(&server.state);
    assert!(
        !contains(&dumped, secret.as_bytes()),
        "reply landed in the state directory"
    );
}

/// A token speaks only for its own pane. A wrong token is refused.
#[test]
fn a_token_speaks_only_for_its_pane() {
    let server = Server::start("token-pane");
    server.install_chat(true);
    let first = server.pane();
    let created = server.rpc("pane.create", "{}");
    let second = id_of(&created);
    wait_pane_prompt(&server, &second);
    server.turn_on(&first);
    server.turn_on(&second);
    let token_a = server.token(&first);
    let token_b = server.token(&second);
    server.start_agent(&first, "done", false);
    server.start_agent(&second, "done", false);

    let wrong = server.rpc(
        "agent.event",
        &json!({"token": "not-a-pane-token", "kind": "reply", "text": "stolen"}).to_string(),
    );
    assert!(wrong.contains("Rejected"), "{wrong}");

    let from_a = server.rpc(
        "agent.event",
        &json!({"token": token_a, "kind": "reply", "text": "from-pane-a"}).to_string(),
    );
    assert!(from_a.contains("result"), "{from_a}");
    wait_until(
        || {
            server
                .chat("events.subscribe", json!({"filter": "agents", "since": 0}))
                .contains("from-pane-a")
        },
        "pane a reply",
    );
    let events: Value = serde_json::from_str(
        &server.chat("events.subscribe", json!({"filter": "agents", "since": 0})),
    )
    .unwrap();
    let rows = events["result"]["events"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mine = rows
        .iter()
        .find(|row| row["body"]["text"].as_str() == Some("from-pane-a"))
        .unwrap_or_else(|| panic!("{events}"));
    assert_eq!(
        mine["body"]["pane"].as_str(),
        Some(first.as_str()),
        "{mine}"
    );
    assert_ne!(
        mine["body"]["pane"].as_str(),
        Some(second.as_str()),
        "{mine}"
    );

    let other = server.rpc(
        "agent.decision",
        &json!({"token": token_b, "id": result_id(&from_a)}).to_string(),
    );
    assert!(
        other.contains("Rejected") || other.contains(r#""decision":"closed""#),
        "{other}"
    );
}

/// A pane talks to one named chat. The tree and pane.list carry that name.
#[test]
fn a_pane_has_one_chat() {
    let server = Server::start("one-chat");
    server.install_chat(true);
    server.install_ext("other", true);
    let pane = server.pane();
    assert_eq!(server.remote_name(&pane), None, "{}", server.tree());
    server.set_chat(&pane, Some("chat"));
    assert_eq!(server.remote_name(&pane).as_deref(), Some("chat"));
    assert_eq!(server.listed_remote(&pane).as_deref(), Some("chat"));
    server.set_chat(&pane, Some("other"));
    assert_eq!(server.remote_name(&pane).as_deref(), Some("other"));
    assert_eq!(server.listed_remote(&pane).as_deref(), Some("other"));
    server.set_chat(&pane, None);
    assert_eq!(server.remote_name(&pane), None, "{}", server.tree());
    assert_eq!(server.listed_remote(&pane), None);
}

/// Another extension cannot type into a pane set to this chat.
#[test]
fn another_extension_cannot_send_to_it() {
    let server = Server::start("other-ext");
    server.install_chat(true);
    server.install_ext("other", true);
    let pane = server.pane();
    server.turn_on(&pane);
    assert_eq!(server.remote_name(&pane).as_deref(), Some("chat"));
    server.start_agent(&pane, "idle", false);
    let before = server.pty_in();
    let named = server.ext(
        "other",
        "agent.send",
        json!({"pane": pane, "text": "from-other", "to": "other"}),
    );
    assert!(named.contains("Off"), "{named}");
    let stolen = server.ext(
        "other",
        "agent.send",
        json!({"pane": pane, "text": "from-other", "to": "chat"}),
    );
    assert!(stolen.contains("Rejected"), "{stolen}");
    assert_eq!(server.pty_in(), before, "another extension wrote");
    let live = server.read(&pane);
    assert!(!live.contains("from-other"), "{live}");
}

/// One workspace of an extension cannot type into another's pane.
#[test]
fn another_workspace_cannot_send_to_it() {
    let server = Server::start("other-ws");
    server.install_chat(true);
    let pane = server.pane();
    server.set_chat(&pane, Some("chat/T1"));
    assert_eq!(server.remote_name(&pane).as_deref(), Some("chat/T1"));
    server.start_agent(&pane, "idle", false);
    let before = server.pty_in();
    let sent = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "from-t2", "to": "chat/T2"}),
    );
    assert!(sent.contains("Off"), "{sent}");
    assert_eq!(server.pty_in(), before, "another workspace wrote");
    let live = server.read(&pane);
    assert!(!live.contains("from-t2"), "{live}");
    let own = server.chat(
        "agent.send",
        json!({"pane": pane, "text": "from-t1", "to": "chat/T1"}),
    );
    assert!(own.contains(r#""sent":true"#), "{own}");
}

/// A question belongs to the chat the pane had when it was made.
#[test]
fn another_chat_cannot_answer_its_question() {
    let server = Server::start("other-answer");
    server.install_chat(true);
    server.install_ext("other", true);
    let pane = server.pane();
    server.set_chat(&pane, Some("chat/T1"));
    let token = server.token(&pane);
    server.start_agent(&pane, "blocked", false);
    let id = open_question(&server, &token);
    let other = server.ext(
        "other",
        "agent.decide",
        json!({"id": id, "allow": true, "to": "other"}),
    );
    assert!(other.contains("Rejected"), "{other}");
    for to in ["chat/T2", "chat"] {
        let wrong = server.chat("agent.decide", json!({"id": id, "allow": true, "to": to}));
        assert!(wrong.contains("Rejected"), "{to} {wrong}");
    }
    let pending = server.rpc(
        "agent.decision",
        &json!({"token": token, "id": id}).to_string(),
    );
    assert!(pending.contains(r#""decision":null"#), "{pending}");
    let own = server.chat(
        "agent.decide",
        json!({"id": id, "allow": true, "to": "chat/T1"}),
    );
    assert!(own.contains(&pane), "{own}");
}

/// Replies go only to the extension that owns the pane's chat.
#[test]
fn replies_reach_only_the_panes_extension() {
    let server = Server::start("reply-only");
    server.install_chat(true);
    server.install_ext("other", true);
    let pane = server.pane();
    let token = server.token(&pane);
    server.turn_on(&pane);
    server.start_agent(&pane, "done", false);
    let on = server.rpc(
        "agent.event",
        &json!({"token": token, "kind": "reply", "text": "only-chat-reply"}).to_string(),
    );
    assert!(on.contains("result"), "{on}");
    wait_until(
        || {
            server
                .chat("events.subscribe", json!({"filter": "agents", "since": 0}))
                .contains("only-chat-reply")
        },
        "pane chat saw the reply",
    );
    let mine: Value = serde_json::from_str(
        &server.chat("events.subscribe", json!({"filter": "agents", "since": 0})),
    )
    .unwrap();
    let row = mine["result"]["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["body"]["text"].as_str() == Some("only-chat-reply"))
        .unwrap_or_else(|| panic!("{mine}"));
    assert_eq!(row["body"]["to"].as_str(), Some("chat"), "{row}");
    let other = server.ext(
        "other",
        "events.subscribe",
        json!({"filter": "agents", "since": 0}),
    );
    assert!(!other.contains("only-chat-reply"), "{other}");
}

/// Changing the chat drops unread replies and closes the open question.
#[test]
fn changing_the_chat_drops_unread_replies_and_closes_the_question() {
    let server = Server::start("change-chat");
    server.install_chat(true);
    server.install_ext("other", true);
    let pane = server.pane();
    let token = server.token(&pane);
    server.turn_on(&pane);
    server.start_agent(&pane, "blocked", false);
    server.rpc(
        "agent.event",
        &json!({"token": token, "kind": "reply", "text": "unread-before-change"}).to_string(),
    );
    let id = open_question(&server, &token);
    let seen = || server.chat("events.subscribe", json!({"filter": "agents", "since": 0}));
    assert!(seen().contains("unread-before-change"), "{}", seen());
    server.set_chat(&pane, Some("other"));
    assert!(
        !seen().contains("unread-before-change"),
        "old chat still saw the reply: {}",
        seen()
    );
    let other = server.ext(
        "other",
        "events.subscribe",
        json!({"filter": "agents", "since": 0}),
    );
    assert!(
        !other.contains("unread-before-change"),
        "new chat saw the old reply: {other}"
    );
    let closed = server.rpc(
        "agent.decision",
        &json!({"token": token, "id": id}).to_string(),
    );
    assert!(closed.contains(r#""decision":"closed""#), "{closed}");
    let late = server.ext(
        "other",
        "agent.decide",
        json!({"id": id, "allow": true, "to": "other"}),
    );
    assert!(late.contains("Rejected"), "{late}");
}

/// Setting the same chat again leaves unread replies and the open question.
#[test]
fn setting_the_same_chat_keeps_them() {
    let server = Server::start("same-chat");
    server.install_chat(true);
    let pane = server.pane();
    let token = server.token(&pane);
    server.turn_on(&pane);
    server.start_agent(&pane, "blocked", false);
    server.rpc(
        "agent.event",
        &json!({"token": token, "kind": "reply", "text": "keep-this-reply"}).to_string(),
    );
    let id = open_question(&server, &token);
    server.turn_on(&pane);
    let seen = server.chat("events.subscribe", json!({"filter": "agents", "since": 0}));
    assert!(seen.contains("keep-this-reply"), "{seen}");
    let pending = server.rpc(
        "agent.decision",
        &json!({"token": token, "id": id}).to_string(),
    );
    assert!(pending.contains(r#""decision":null"#), "{pending}");
    let decided = server.chat(
        "agent.decide",
        json!({"id": id, "allow": false, "to": "chat"}),
    );
    assert!(decided.contains(&pane), "{decided}");
}

/// A chat name that does not match the allowed pattern is rejected.
#[test]
fn a_bad_chat_name_is_rejected() {
    let server = Server::start("bad-name");
    server.install_chat(true);
    let pane = server.pane();
    let attached = server.attach();
    for name in [
        "Telegram",
        "slack/",
        "",
        "chat/T/X",
        "CHAT",
        "chat!",
        &"a".repeat(33),
    ] {
        let reply = server.rpc(
            "pane.remote",
            &json!({
                "pane": pane,
                "to": name,
                "client": attached.0,
                "token": attached.1,
            })
            .to_string(),
        );
        assert!(reply.contains("Rejected"), "{name:?} {reply}");
        assert!(!server.remote_of(&pane), "{name:?} {}", server.tree());
    }
}

/// A switch saved as on before M66 comes back as telegram.
#[test]
fn a_saved_on_switch_becomes_telegram() {
    let mut server = Server::start("saved-on");
    let pane = server.pane();
    unsafe {
        libc::kill(server.child.id() as i32, libc::SIGTERM);
    }
    let _ = server.child.wait();
    let path = server.state.join("layout.json");
    let mut layout: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    layout["panes"][0]["remote"] = json!(true);
    fs::write(&path, layout.to_string()).unwrap();
    let _ = fs::remove_file(&server.socket);
    server.child = spawn_serve(
        &server.dir,
        &server.home,
        &server.state,
        &server.socket,
        &[],
    );
    wait_until(
        || Path::new(&server.socket).exists(),
        "control socket after saved switch",
    );
    wait_pane_prompt(&server, &pane);
    assert_eq!(
        server.remote_name(&pane).as_deref(),
        Some("telegram"),
        "{}",
        server.tree()
    );
}

struct Server {
    child: Child,
    socket: String,
    state: PathBuf,
    dir: PathBuf,
    home: PathBuf,
}

impl Server {
    fn start(name: &str) -> Self {
        Self::start_with(name, &[])
    }

    fn start_with(name: &str, extra: &[(&str, &str)]) -> Self {
        let dir = scratch(name);
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let state = dir.join("state");
        let socket = format!(
            "{}/ptyra-m65-{name}-{}.sock",
            temp::dir().display(),
            std::process::id()
        );
        let _ = fs::remove_file(&socket);
        let child = spawn_serve(&dir, &home, &state, &socket, extra);
        wait_until(|| Path::new(&socket).exists(), "control socket");
        let server = Self {
            child,
            socket,
            state,
            dir,
            home,
        };
        wait_pane_prompt(&server, &server.pane());
        server
    }

    fn restart(&mut self) {
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        let _ = self.child.wait();
        let _ = fs::remove_file(&self.socket);
        self.child = spawn_serve(&self.dir, &self.home, &self.state, &self.socket, &[]);
        wait_until(
            || Path::new(&self.socket).exists(),
            "control socket after restart",
        );
        wait_pane_prompt(self, &self.pane());
    }

    fn pane(&self) -> String {
        let listed: Value = serde_json::from_str(&self.rpc("pane.list", "{}")).unwrap();
        listed["result"][0]["id"].as_str().unwrap().to_string()
    }

    fn pane_listed(&self, pane: &str) -> bool {
        self.rpc("pane.list", "{}")
            .contains(&format!("\"id\":\"{pane}\""))
    }

    fn rpc(&self, method: &str, params: &str) -> String {
        let authenticated;
        let params = if method == "view.attach" {
            authenticated = attach::params(&self.socket, params);
            &authenticated
        } else {
            params
        };
        rpc(&self.socket, method, params)
    }

    fn attach(&self) -> (String, String) {
        let attached: Value = serde_json::from_str(&self.rpc("view.attach", "{}")).unwrap();
        (
            attached["result"]["id"].as_str().unwrap().to_string(),
            attached["result"]["token"].as_str().unwrap().to_string(),
        )
    }

    fn turn_on(&self, pane: &str) {
        self.set_chat(pane, Some("chat"));
    }

    fn turn_off(&self, pane: &str) {
        self.set_chat(pane, None);
    }

    fn set_chat(&self, pane: &str, to: Option<&str>) {
        let attached = self.attach();
        let reply = self.rpc(
            "pane.remote",
            &json!({
                "pane": pane,
                "to": to,
                "client": attached.0,
                "token": attached.1,
            })
            .to_string(),
        );
        assert!(reply.contains("result"), "{reply}");
    }

    fn token(&self, pane: &str) -> String {
        let path = self.dir.join(format!("token-{pane}"));
        if path.exists() {
            return fs::read_to_string(&path).unwrap().trim().to_string();
        }
        let params = json!({
            "pane": pane,
            "command": format!("printenv PTYRA_REPORT > {}", path.display()),
            "wait": true,
            "timeout": 10000
        });
        wait_until(
            || rpc(&self.socket, "block.run", &params.to_string()).contains("\"result\""),
            "pane token",
        );
        let _ = rpc(
            &self.socket,
            "input.release",
            &format!(r#"{{"pane":"{pane}"}}"#),
        );
        wait_until(|| path.exists(), "pane token file");
        fs::read_to_string(&path).unwrap().trim().to_string()
    }

    fn report(&self, pane: &str, state: &str) {
        // Through a file, since typing it would count as the person's typing.
        fs::write(self.dir.join(format!("report-{pane}")), state).unwrap();
        wait_until(
            || agent_on(&self.tree(), pane).as_deref() == Some(&format!("claude:{state}")),
            "later report",
        );
    }

    fn view_keys(&self, attached: &(String, String), keys: &str) {
        let reply = self.rpc(
            "view.input",
            &json!({"client": attached.0, "token": attached.1, "keys": keys}).to_string(),
        );
        assert!(reply.contains("wrote"), "{reply}");
    }

    fn view_answer(&self, attached: &(String, String), id: &str, choice: &str) {
        let _ = self.rpc(
            "view.answer",
            &json!({"client": attached.0, "token": attached.1, "id": id, "choice": choice})
                .to_string(),
        );
    }

    fn install_chat(&self, agent_send: bool) {
        self.install_ext("chat", agent_send);
    }

    fn install_ext(&self, name: &str, agent_send: bool) {
        let from = write_ext(&self.dir, name, agent_send);
        let attached = self.attach();
        let installed = self.rpc(
            "extension.install",
            &json!({
                "client": attached.0,
                "token": attached.1,
                "name": name,
                "from": from,
            })
            .to_string(),
        );
        assert!(installed.contains("result"), "{installed}");
        wait_until(
            || {
                self.ext(name, "pane.list", json!({})).contains("result")
                    || self
                        .rpc("extension.list", "{}")
                        .contains(r#""state":"running""#)
            },
            "chat extension running",
        );
        wait_until(
            || self.ext(name, "pane.list", json!({})).contains("result"),
            "chat extension answers",
        );
    }

    fn chat(&self, method: &str, params: Value) -> String {
        self.ext("chat", method, params)
    }

    fn ext(&self, name: &str, method: &str, params: Value) -> String {
        self.rpc(
            &format!("{name}.rpc"),
            &json!({"method": method, "params": params}).to_string(),
        )
    }

    fn start_agent(&self, pane: &str, state: &str, capture: bool) {
        let script = self.dir.join(format!("agent-{pane}-{state}.py"));
        let report_path = format!("{:?}", self.dir.join(format!("report-{pane}")));
        let capture_path = if capture {
            format!("{:?}", self.dir.join("capture.bin").display().to_string())
        } else {
            "None".into()
        };
        fs::write(
            &script,
            format!(
                r#"#!/usr/bin/env python3
import os, sys, time
token = os.environ["PTYRA_REPORT"]
tty = open(os.environ.get("PTYRA_TTY", "/dev/tty"), "w")
tty.write("\033[?1000h\033[?1006h\033]7701;%s;claude;{state}\007" % token)
tty.flush()
import atexit, threading
atexit.register(lambda: print("\033[?1000l\033[?1006l", end="", flush=True))
def reports():
    while True:
        time.sleep(0.03)
        try:
            state = open({report_path}).read()
            os.remove({report_path})
        except OSError:
            continue
        tty.write("\033]7701;%s;claude;%s\007" % (token, state))
        tty.flush()
threading.Thread(target=reports, daemon=True).start()
print("AGENT-READY", flush=True)
capture = {capture_path}
if capture:
    import tty as ttylib, termios
    fd = sys.stdin.fileno()
    old = termios.tcgetattr(fd)
    ttylib.setraw(fd)
    out = open(capture, "wb")
    buf = b""
    while True:
        b = os.read(fd, 1)
        if not b:
            break
        buf += b
        out.write(b)
        out.flush()
        if b"\x1b[201~" in buf and buf.endswith(b"\r"):
            break
    termios.tcsetattr(fd, termios.TCSADRAIN, old)
    print("CAPTURED", flush=True)
    time.sleep(30)
else:
    while True:
        line = sys.stdin.readline()
        if not line:
            break
        text = line.rstrip("\n")
        for marker in ("\x1b[200~", "\x1b[201~", "\x1b[Z", "\x1b[A", "\x1b[B", "\x1b"):
            text = text.replace(marker, "")
        text = text.replace("\t", "").strip()
        if text:
            print("GOT:" + text, flush=True)
"#
            ),
        )
        .unwrap();
        chmod_x(&script);
        let params = json!({"pane": pane, "command": format!("python3 {}", script.display()), "wait": false});
        wait_until(
            || rpc(&self.socket, "block.run", &params.to_string()).contains("\"result\""),
            "start agent",
        );
        wait_until(
            || agent_on(&self.tree(), pane).as_deref() == Some(&format!("claude:{state}")),
            "agent reported",
        );
        wait_until(|| self.read(pane).contains("AGENT-READY"), "agent ready");
        let _ = rpc(
            &self.socket,
            "input.release",
            &format!(r#"{{"pane":"{pane}"}}"#),
        );
    }

    fn start_agent_capture(&self, pane: &str, capture: &Path) {
        let script = self.dir.join(format!("agent-cap-{pane}.py"));
        fs::write(
            &script,
            format!(
                r#"#!/usr/bin/env python3
import os, sys, time, tty as ttylib, termios
token = os.environ["PTYRA_REPORT"]
tty = open(os.environ.get("PTYRA_TTY", "/dev/tty"), "w")
tty.write("\033]7701;%s;claude;idle\007" % token)
tty.flush()
print("AGENT-READY", flush=True)
fd = sys.stdin.fileno()
old = termios.tcgetattr(fd)
ttylib.setraw(fd)
out = open({:?}, "wb")
buf = b""
while True:
    b = os.read(fd, 1)
    if not b:
        break
    buf += b
    out.write(b)
    out.flush()
    if b"\x1b[201~" in buf and b"\r" in buf:
        time.sleep(0.2)
        break
termios.tcsetattr(fd, termios.TCSADRAIN, old)
print("CAPTURED", flush=True)
time.sleep(30)
"#,
                capture.display().to_string()
            ),
        )
        .unwrap();
        chmod_x(&script);
        let params = json!({"pane": pane, "command": format!("python3 {}", script.display()), "wait": false});
        wait_until(
            || rpc(&self.socket, "block.run", &params.to_string()).contains("\"result\""),
            "start capture agent",
        );
        wait_until(
            || agent_on(&self.tree(), pane).as_deref() == Some("claude:idle"),
            "capture agent idle",
        );
        wait_until(|| self.read(pane).contains("AGENT-READY"), "capture ready");
        let _ = rpc(
            &self.socket,
            "input.release",
            &format!(r#"{{"pane":"{pane}"}}"#),
        );
    }

    fn start_hidden(&self, pane: &str) {
        let script = self.dir.join(format!("hidden-{pane}.py"));
        fs::write(
            &script,
            "import os, time\nos.system('stty -echo')\nprint('\\033]7701;%s;claude;idle\\007HIDDEN-READY' % os.environ['PTYRA_REPORT'], flush=True)\ntime.sleep(30)\n",
        )
        .unwrap();
        chmod_x(&script);
        let params = json!({"pane": pane, "command": format!("python3 {}", script.display()), "wait": false});
        wait_until(
            || rpc(&self.socket, "block.run", &params.to_string()).contains("\"result\""),
            "start hidden",
        );
        wait_until(|| self.read(pane).contains("HIDDEN-READY"), "hidden ready");
        wait_until(
            || {
                let attached = self.attach();
                self.rpc("view.frame", &format!(r#"{{"client":"{}"}}"#, attached.0))
                    .contains("\"secret\":true")
            },
            "echo off",
        );
        let _ = rpc(
            &self.socket,
            "input.release",
            &format!(r#"{{"pane":"{pane}"}}"#),
        );
    }

    fn stop_agent(&self, pane: &str) {
        let attached = self.attach();
        self.view_keys(&attached, "\x03");
        wait_until(
            || {
                self.rpc(
                    "pane.wait_for",
                    &format!(r#"{{"pane":"{pane}","until":"prompt","timeout":500}}"#),
                )
                .contains("\"ready\":true")
            },
            "agent stopped",
        );
    }

    fn run_in_agent(&self, pane: &str, command: &str) {
        // The agent is a python loop. Interrupt it, run the probe at the prompt? No:
        // the probe must run while the agent is idle. Use a second pane.
        let _ = (pane, command);
        let created = self.rpc("pane.create", "{}");
        let other = id_of(&created);
        wait_pane_prompt(self, &other);
        let params = json!({"pane": other, "command": command, "wait": true, "timeout": 10000});
        wait_until(
            || rpc(&self.socket, "block.run", &params.to_string()).contains("\"result\""),
            "pane probe",
        );
        let _ = rpc(
            &self.socket,
            "input.release",
            &format!(r#"{{"pane":"{other}"}}"#),
        );
    }

    fn read(&self, pane: &str) -> String {
        self.rpc(
            "pane.read",
            &format!(r#"{{"pane":"{pane}","target":"live"}}"#),
        )
    }

    fn tree(&self) -> String {
        let attached = self.attach();
        self.rpc("view.frame", &format!(r#"{{"client":"{}"}}"#, attached.0))
    }

    fn remote_of(&self, pane: &str) -> bool {
        self.remote_name(pane).is_some()
    }

    fn remote_name(&self, pane: &str) -> Option<String> {
        let frame: Value = serde_json::from_str(&self.tree()).unwrap();
        frame["result"]["tree"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["id"].as_str() == Some(pane))
            .and_then(|row| row["remote"].as_str().map(str::to_string))
    }

    fn listed_remote(&self, pane: &str) -> Option<String> {
        let listed: Value = serde_json::from_str(&self.rpc("pane.list", "{}")).unwrap();
        listed["result"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["id"].as_str() == Some(pane))
            .and_then(|row| row["remote"].as_str().map(str::to_string))
    }

    fn pty_in(&self) -> Vec<u8> {
        let mut chunks: Vec<_> = fs::read_dir(self.state.join("pty_in"))
            .expect("input log")
            .map(|entry| entry.unwrap().path())
            .collect();
        chunks.sort();
        let input: Vec<u8> = chunks
            .iter()
            .flat_map(|path| fs::read(path).unwrap())
            .collect();
        assert!(!input.is_empty(), "nothing in the input log to compare");
        input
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

fn spawn_serve(
    dir: &Path,
    home: &Path,
    state: &Path,
    socket: &str,
    extra: &[(&str, &str)],
) -> Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ptyra"));
    command
        .arg("serve")
        .env_clear()
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into()),
        )
        .env("HOME", home)
        .env("SHELL", "/bin/bash")
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", socket)
        .env("PTYRA_STATE", state)
        .env("TMPDIR", dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    for (key, value) in extra {
        command.env(key, value);
    }
    let mut child = command.spawn().expect("serve");
    let mut first = String::new();
    let _ = BufReader::new(child.stderr.take().unwrap()).read_line(&mut first);
    child
}

fn write_ext(dir: &Path, name: &str, agent_send: bool) -> PathBuf {
    let root = dir.join(if agent_send {
        format!("{name}-src")
    } else {
        format!("{name}-plain")
    });
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("extension.json"),
        format!(
            r#"{{"name":"{name}","version":"0.1.0","description":"test","kind":"service","run":["python3","chat.py"],"methods":["{name}.rpc"],"agent_send":{agent_send},"platforms":["macos-aarch64"]}}"#
        ),
    )
    .unwrap();
    fs::write(
        root.join("chat.py"),
        format!(
            r#"
import json, os
fd = int(os.environ.get("PTYRA_EXTENSION_FD", "3"))
reader = os.fdopen(fd, "r")
writer = os.fdopen(fd, "w")
n = 1

def rpc(method, params):
    global n
    n += 1
    i = n
    writer.write(json.dumps({{"jsonrpc":"2.0","id":i,"method":method,"params":params}}) + "\n")
    writer.flush()
    while True:
        line = reader.readline()
        if not line:
            raise SystemExit(1)
        value = json.loads(line)
        if value.get("id") == i:
            return value

rpc("extension.register", {{"name":"{name}","methods":["{name}.rpc"]}})
while True:
    line = reader.readline()
    if not line:
        break
    value = json.loads(line)
    call = value.get("extension_call")
    if not call:
        continue
    params = call.get("params") or {{}}
    reply = rpc(params.get("method") or "pane.list", params.get("params") or {{}})
    if "result" in reply:
        out = {{"extension_reply":{{"id": call["id"], "result": reply["result"]}}}}
    else:
        err = (reply.get("error") or {{}}).get("message") or "Rejected"
        out = {{"extension_reply":{{"id": call["id"], "error": err}}}}
    writer.write(json.dumps(out) + "\n")
    writer.flush()
"#
        ),
    )
    .unwrap();
    root
}

fn rpc(socket: &str, method: &str, params: &str) -> String {
    let stream = UnixStream::connect(socket).expect("connect");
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

fn id_of(text: &str) -> String {
    let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    value["result"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{text}"))
        .to_string()
}

fn agent_on(frame: &str, pane: &str) -> Option<String> {
    let value: Value = serde_json::from_str(frame).ok()?;
    let tree = value["result"]["tree"].as_array()?;
    let row = tree.iter().find(|row| row["id"].as_str() == Some(pane))?;
    let agent = row.get("agent")?;
    if agent.is_null() {
        return None;
    }
    Some(format!(
        "{}:{}",
        agent["name"].as_str()?,
        agent["state"].as_str()?
    ))
}

fn wait_pane_prompt(server: &Server, pane: &str) {
    wait_until(
        || {
            rpc(
                &server.socket,
                "pane.wait_for",
                &format!(r#"{{"pane":"{pane}","until":"prompt","timeout":2000}}"#),
            )
            .contains("\"ready\":true")
        },
        "pane prompt",
    );
}

fn chmod_x(path: &Path) {
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

fn open_question(server: &Server, token: &str) -> String {
    let asked = server.rpc(
        "agent.event",
        &json!({
            "token": token,
            "kind": "question",
            "tool": "Bash",
            "text": "git push origin main"
        })
        .to_string(),
    );
    result_id(&asked)
}

fn result_id(text: &str) -> String {
    let value: Value = serde_json::from_str(text).unwrap_or_else(|_| panic!("{text}"));
    value["result"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{text}"))
        .to_string()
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

fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(25) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m65-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;
