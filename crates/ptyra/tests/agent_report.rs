//! M44: an agent's hook reports its pane's state with the pane's PTYRA_REPORT token.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// A report with the pane's token sets that pane's `agent`.
#[test]
fn report_with_token_sets_pane_agent() {
    let server = Server::start("token");
    let token = server.token();
    let attached = server.rpc("view.attach", "{}");
    let client = id_of(&attached);
    let since = cursor_of(&server.rpc("events.subscribe", r#"{"filter":"occupants"}"#));
    // Stay in the command so the next prompt's `A` does not clear the agent yet.
    server.run_nowait(&format!(
        "printf '\\033]7701;%s;claude;working\\007' '{token}'; sleep 3"
    ));
    wait_until(
        || agent_of(&server.tree()).as_deref() == Some("claude:working"),
        "tree agent working",
    );
    let listed = server.rpc("pane.list", "{}");
    assert!(
        listed.contains(r#""agent":{"name":"claude","state":"working"}"#),
        "{listed}"
    );
    let frame = server.rpc("view.frame", &format!(r#"{{"client":"{client}"}}"#));
    assert!(
        frame.contains(r#""agent":{"name":"claude","state":"working"}"#),
        "{frame}"
    );
    let events = server.rpc(
        "events.subscribe",
        &format!(r#"{{"filter":"occupants","since":{since}}}"#),
    );
    assert!(
        events.contains(r#""name":"claude""#) && events.contains(r#""state":"working""#),
        "{events}"
    );
    wait_until(
        || {
            server
                .rpc("pane.wait_for", r#"{"until":"prompt","timeout":500}"#)
                .contains("\"ready\":true")
        },
        "first command finished",
    );
    server.rpc("input.release", "{}");
    server.run_nowait(&format!(
        "printf '\\033]7701;%s;claude;working\\007' '{token}'; sleep 1; printf '\\033]7701;%s;claude;clear\\007' '{token}'; sleep 2"
    ));
    wait_until(
        || agent_of(&server.tree()).as_deref() == Some("claude:working"),
        "working before clear",
    );
    wait_until(
        || agent_of(&server.tree()).is_none(),
        "clear sets agent null",
    );
    server.rpc("input.release", "{}");
}

/// No agent says its question was answered. A person's answer makes `blocked` stale at once,
/// and moving through the choices or an API key does not.
#[test]
fn an_answer_ends_blocked() {
    let server = Server::start("answer");
    let token = server.token();
    let attached: serde_json::Value =
        serde_json::from_str(&server.rpc("view.attach", "{}")).expect("attach");
    let (client, view) = (&attached["result"]["id"], &attached["result"]["token"]);
    server.run_nowait(&format!(
        "printf '\\033]7701;%s;claude;blocked\\007' '{token}'; read -r x; sleep 1; printf '\\033]7701;%s;claude;blocked\\007' '{token}'; sleep 5"
    ));
    let is = |state: &str| agent_of(&server.tree()).as_deref() == Some(state);
    let press = |keys: &str| {
        server.rpc(
            "view.input",
            &serde_json::json!({"client": client, "token": view, "keys": keys}).to_string(),
        )
    };
    wait_until(|| is("claude:blocked"), "blocked");
    server.rpc("input.release", "{}");
    for keys in ["\x1b[B", "\t", " ", "\x7f"] {
        let wrote = press(keys);
        assert!(
            !wrote.contains("\"wrote\":0") && wrote.contains("wrote"),
            "{wrote}"
        );
        assert!(is("claude:blocked"), "{keys:?} is not an answer");
    }
    press("\r");
    assert!(!is("claude:blocked"), "Enter answered it");
    // The next question is a new report.
    wait_until(|| is("claude:blocked"), "blocked again");
    press("\x1b");
    assert!(is("claude:unknown"), "Esc answered it: {}", server.tree());
}

/// Clicking a choice answers a question too. A drag, another button, and the wheel do not.
#[test]
fn a_click_ends_blocked() {
    let server = Server::start("click");
    let token = server.token();
    let attached: serde_json::Value =
        serde_json::from_str(&server.rpc("view.attach", "{}")).expect("attach");
    let (client, view) = (&attached["result"]["id"], &attached["result"]["token"]);
    server.run_nowait(&format!(
        "printf '\\033[?1002h\\033[?1006h\\033]7701;%s;claude;blocked\\007' '{token}'; sleep 5"
    ));
    let is = |state: &str| agent_of(&server.tree()).as_deref() == Some(state);
    let send = |method: &str, mut params: serde_json::Value| {
        params["client"] = client.clone();
        params["token"] = view.clone();
        let wrote = server.rpc(method, &params.to_string());
        assert!(
            wrote.contains("\"wrote\":") && !wrote.contains("\"wrote\":0"),
            "{wrote}"
        );
    };
    let mouse = |action: &str, button: &str, col: u16| {
        send(
            "view.mouse",
            serde_json::json!({"row": 3, "col": col, "action": action, "button": button}),
        )
    };
    wait_until(|| is("claude:blocked"), "blocked");
    server.rpc("input.release", "{}");
    mouse("press", "right", 4);
    mouse("release", "right", 4);
    assert!(is("claude:blocked"), "a right click is not an answer");
    mouse("press", "left", 4);
    mouse("move", "left", 8);
    mouse("release", "left", 8);
    assert!(is("claude:blocked"), "a drag is not an answer");
    send(
        "view.wheel",
        serde_json::json!({"row": 3, "col": 4, "lines": 1}),
    );
    assert!(is("claude:blocked"), "the wheel is not an answer");
    mouse("press", "left", 4);
    assert!(is("claude:blocked"), "a press alone is not a click");
    mouse("release", "left", 4);
    assert!(
        is("claude:unknown"),
        "a click answered it: {}",
        server.tree()
    );
}

/// A wrong token, a bad name, or an unknown state changes nothing.
/// Agents run hooks with no controlling terminal, where `/dev/tty` cannot be opened. The
/// pane's `PTYRA_TTY` still reaches it, for `ptyra report` and the printed hook line.
#[test]
fn hook_without_a_controlling_terminal_reports_by_path() {
    let server = Server::start("notty");
    let bin = env!("CARGO_BIN_EXE_ptyra");
    // perl forks, leaves the session with setsid, and runs the command with no terminal.
    let detached = |inner: &str| {
        format!("perl -MPOSIX -e 'fork and exit; POSIX::setsid(); exec @ARGV' sh -c '{inner}'")
    };
    server.run_nowait(&format!(
        "{}; sleep 3",
        detached(&format!("{bin} report claude working"))
    ));
    wait_until(
        || agent_of(&server.tree()).as_deref() == Some("claude:working"),
        "ptyra report without a terminal",
    );
    wait_until(
        || {
            server
                .rpc("pane.wait_for", r#"{"until":"prompt","timeout":500}"#)
                .contains("\"ready\":true")
        },
        "first command finished",
    );
    server.rpc("input.release", "{}");
    let hooks = Command::new(bin)
        .args(["hooks", "claude"])
        .output()
        .expect("hooks");
    let config: serde_json::Value = serde_json::from_slice(&hooks.stdout).expect("json");
    let line = config["hooks"]["Notification"][0]["hooks"][0]["command"]
        .as_str()
        .expect("command")
        .to_string();
    let script = server.dir.join("hook.sh");
    fs::write(&script, &line).unwrap();
    server.run_nowait(&format!(
        "{}; sleep 3",
        detached(&format!("sh {}", script.display()))
    ));
    wait_until(
        || agent_of(&server.tree()).as_deref() == Some("claude:blocked"),
        "printed hook without a terminal",
    );
}

#[test]
fn report_without_token_changes_nothing() {
    let server = Server::start("bad");
    let token = server.token();
    server.run_nowait(&format!(
        "printf '\\033]7701;%s;claude;working\\007' '{token}'; printf '\\033]7701;deadbeef;claude;idle\\007'; printf '\\033]7701;%s;Claude;idle\\007' '{token}'; printf '\\033]7701;%s;claude;paused\\007' '{token}'; sleep 3"
    ));
    wait_until(
        || agent_of(&server.tree()).as_deref() == Some("claude:working"),
        "seed agent",
    );
    thread::sleep(Duration::from_millis(400));
    assert_eq!(
        agent_of(&server.tree()).as_deref(),
        Some("claude:working"),
        "{}",
        server.tree()
    );
    server.rpc("input.release", "{}");
}

/// The sequence never reaches cells, block text, pty_out, search, or a client.
#[test]
fn report_never_reaches_cells_or_logs() {
    let server = Server::start("strip");
    let token = server.token();
    let attached = server.rpc("view.attach", "{}");
    let client = id_of(&attached);
    let script = server.dir.join("strip.sh");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf 'before-mark\\n'\nprintf '\\033]7701;%s;claude;working\\007' '{token}'\nprintf 'after-mark\\n'\nsleep 3\n"
        ),
    )
    .unwrap();
    chmod_x(&script);
    let ran = server.run_nowait(&format!("sh {}", script.display()));
    let block = id_of(&ran);
    wait_until(
        || agent_of(&server.tree()).as_deref() == Some("claude:working"),
        "agent set from the report",
    );
    wait_until(
        || {
            server
                .rpc("pane.read", r#"{"target":"live"}"#)
                .contains("after-mark")
        },
        "marks painted",
    );
    let live = server.rpc("pane.read", r#"{"target":"live"}"#);
    assert!(
        live.contains("before-mark") && live.contains("after-mark"),
        "{live}"
    );
    assert!(!live.contains("7701") && !live.contains(&token), "{live}");
    let text = server.rpc(
        "block.get",
        &format!(r#"{{"id":"{block}","output":{{"mode":"head","max_bytes":4096}}}}"#),
    );
    assert!(
        text.contains("before-mark") && text.contains("after-mark"),
        "{text}"
    );
    assert!(
        !text.contains("7701") && !text.contains("claude;working"),
        "{text}"
    );
    let log = read_tree(&server.state);
    assert!(
        !contains(&log, b"]7701;"),
        "pty_out still holds a report sequence"
    );
    let hits = server.rpc(
        "view.search",
        &format!(r#"{{"client":"{client}","query":"7701"}}"#),
    );
    assert!(hits.contains(r#""hits":[]"#), "{hits}");
    let frame = server.rpc("view.frame", &format!(r#"{{"client":"{client}"}}"#));
    assert!(
        !frame.contains("7701") && !frame.contains("claude;working"),
        "{frame}"
    );
    wait_until(
        || {
            server
                .rpc("pane.wait_for", r#"{"until":"prompt","timeout":500}"#)
                .contains("\"ready\":true")
        },
        "strip command finished",
    );
    server.rpc("input.release", "{}");

    // Split across two writes, with a pause so the reader sees two chunks.
    let split = server.dir.join("split.sh");
    fs::write(
        &split,
        format!(
            "#!/bin/sh\nprintf '\\033]7701;%s;claude;id' '{token}'\nsleep 0.2\nprintf 'le\\007'\nprintf 'split-ok\\n'\n"
        ),
    )
    .unwrap();
    chmod_x(&split);
    server.run(&format!("sh {}", split.display()));
    wait_until(
        || {
            server
                .rpc("pane.read", r#"{"target":"live"}"#)
                .contains("split-ok")
        },
        "split report finished",
    );
    let live = server.rpc("pane.read", r#"{"target":"live"}"#);
    assert!(!live.contains("7701") && !live.contains(&token), "{live}");
    let log = read_tree(&server.state);
    assert!(!contains(&log, b"]7701;"), "split report reached pty_out");
    let frame = server.rpc("view.frame", &format!(r#"{{"client":"{client}"}}"#));
    assert!(!frame.contains("7701"), "{frame}");
}

/// The next prompt, process exit, and pane close clear the agent.
#[test]
fn next_prompt_and_exit_clear_the_agent() {
    let server = Server::start("clear");
    let token = server.token();
    let script = server.dir.join("hold.sh");
    fs::write(
        &script,
        format!("#!/bin/sh\nprintf '\\033]7701;%s;claude;working\\007' '{token}'\nsleep 2\n"),
    )
    .unwrap();
    chmod_x(&script);
    let ran = server.run_nowait(&format!("sh {}", script.display()));
    wait_until(
        || agent_of(&server.tree()).as_deref() == Some("claude:working"),
        "agent during the command",
    );
    wait_until(
        || {
            server
                .rpc("block.get", &format!(r#"{{"id":"{}"}}"#, id_of(&ran)))
                .contains("\"state\":\"finished\"")
        },
        "command finished",
    );
    wait_until(
        || agent_of(&server.tree()).is_none(),
        "next prompt cleared the agent",
    );
    server.rpc("input.release", "{}");

    let created = server.rpc("pane.create", "{}");
    let pane = id_of(&created);
    wait_pane_prompt(&server, &pane);
    let token2 = pane_token(&server, &pane);
    let params = serde_json::json!({
        "pane": pane,
        "command": format!("printf '\\033]7701;%s;claude;done\\007' '{token2}'; sleep 3"),
        "wait": false
    });
    wait_until(
        || rpc(&server.socket, "block.run", &params.to_string()).contains("\"result\""),
        "second pane report",
    );
    wait_until(
        || agent_on(&server.tree(), &pane).as_deref() == Some("claude:done"),
        "second pane agent",
    );
    wait_until(
        || {
            rpc(
                &server.socket,
                "pane.wait_for",
                &format!(r#"{{"pane":"{pane}","until":"prompt","timeout":500}}"#),
            )
            .contains("\"ready\":true")
        },
        "second pane prompt",
    );
    rpc(
        &server.socket,
        "input.release",
        &format!(r#"{{"pane":"{pane}"}}"#),
    );
    run_on_pane(&server.socket, &pane, "exit");
    wait_until(
        || {
            !server
                .rpc("pane.list", "{}")
                .contains(&format!("\"id\":\"{pane}\""))
        },
        "exited pane closed",
    );

    let created = server.rpc("pane.create", "{}");
    let pane = id_of(&created);
    wait_pane_prompt(&server, &pane);
    let token3 = pane_token(&server, &pane);
    let params = serde_json::json!({
        "pane": pane,
        "command": format!("printf '\\033]7701;%s;codex;blocked\\007' '{token3}'; sleep 3"),
        "wait": false
    });
    wait_until(
        || rpc(&server.socket, "block.run", &params.to_string()).contains("\"result\""),
        "close pane report",
    );
    wait_until(
        || agent_on(&server.tree(), &pane).as_deref() == Some("codex:blocked"),
        "pane to close has an agent",
    );
    server.rpc("pane.close", &format!(r#"{{"pane":"{pane}"}}"#));
    assert!(
        !server
            .rpc("pane.list", "{}")
            .contains(&format!("\"id\":\"{pane}\"")),
        "closed pane left the list"
    );
}

/// A report never completes a wait, touches an ask, or moves the lease.
#[test]
fn report_does_not_complete_a_wait_or_touch_the_lease() {
    let server = Server::start("wait");
    let token = server.token();
    let ran = server.run_nowait(&format!(
        "printf '\\033]7701;%s;claude;done\\007' '{token}'; sleep 3"
    ));
    let block = id_of(&ran);
    wait_until(
        || agent_of(&server.tree()).as_deref() == Some("claude:done"),
        "report during the wait",
    );
    let waited = server.rpc(
        "pane.wait_for",
        &format!(r#"{{"until":"block","block_id":"{block}","timeout":800}}"#),
    );
    assert!(
        !waited.contains("\"ready\":true"),
        "report completed the wait: {waited}"
    );
    wait_until(
        || {
            server
                .rpc("block.get", &format!(r#"{{"id":"{block}"}}"#))
                .contains("\"state\":\"finished\"")
        },
        "sleep finished",
    );
    server.rpc("input.release", "{}");

    let ran = server.run_nowait(&format!(
        "printf '\\033]7701;%s;claude;working\\007' '{token}'; sleep 3"
    ));
    wait_until(
        || agent_of(&server.tree()).as_deref() == Some("claude:working"),
        "agent while lease held",
    );
    let busy = rpc(
        &server.socket,
        "block.run",
        r#"{"command":"echo lease-still-held","wait":false}"#,
    );
    assert!(
        busy.contains("Busy"),
        "lease was freed by the report: {busy}"
    );
    wait_until(
        || {
            server
                .rpc("block.get", &format!(r#"{{"id":"{}"}}"#, id_of(&ran)))
                .contains("\"state\":\"finished\"")
        },
        "lease command finished",
    );
    server.rpc("input.release", "{}");

    server.run_nowait(&format!(
        "sleep 0.4; printf '\\033]7701;%s;claude;blocked\\007' '{token}'; sleep 2"
    ));
    let asked = server.rpc(
        "ask.open",
        r#"{"prompt":"keep-open","choices":[{"label":"yes","keys":"y"}]}"#,
    );
    assert!(asked.contains("result"), "{asked}");
    wait_until(
        || agent_of(&server.tree()).as_deref() == Some("claude:blocked"),
        "blocked report",
    );
    let asks = server.rpc("ask.list", "{}");
    assert!(
        asks.contains("keep-open") && asks.contains("\"state\":\"open\""),
        "{asks}"
    );
    server.rpc("input.release", "{}");
}

/// An ssh pane the server starts reports through its bootstrap.
#[test]
fn ssh_pane_reports_through_the_bootstrap() {
    let fake = scratch("ssh-bin");
    let bin = fake.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let ssh = bin.join("ssh");
    fs::write(
        &ssh,
        "#!/bin/sh\n# Local stand-in for ssh: run the remote command.\nfor last; do :; done\nexec /bin/sh -c \"$last\"\n",
    )
    .unwrap();
    chmod_x(&ssh);
    // The remote host's own Claude Code gets the same settings (M57).
    let claude = bin.join("claude");
    let args = fake.join("args");
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", args.display());
    fs::write(&claude, script).unwrap();
    chmod_x(&claude);
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let server = Server::start_with("ssh", &[("PATH", path.as_str()), ("SHELL", "/bin/zsh")]);
    let created = server.rpc("pane.create", r#"{"ssh":["fake-host"]}"#);
    let pane = id_of(&created);
    wait_pane_prompt(&server, &pane);
    let token = pane_token(&server, &pane);
    assert!(!token.is_empty(), "bootstrap did not export PTYRA_REPORT");
    let hi = serde_json::json!({"pane": pane, "command": "CLAUDECODE= claude hi", "wait": true});
    wait_until(
        || rpc(&server.socket, "block.run", &hi.to_string()).contains("\"result\""),
        "claude over ssh",
    );
    let settings = ptyra::report::claude_settings();
    assert_eq!(
        fs::read_to_string(&args).unwrap(),
        format!("--settings\n{settings}\nhi\n")
    );
    rpc(
        &server.socket,
        "input.release",
        &format!(r#"{{"pane":"{pane}"}}"#),
    );
    let params = serde_json::json!({
        "pane": pane,
        "command": format!("printf '\\033]7701;%s;claude;working\\007' '{token}'; sleep 3"),
        "wait": false
    });
    let mut ran = String::new();
    wait_until(
        || {
            ran = rpc(&server.socket, "block.run", &params.to_string());
            ran.contains("\"result\"")
        },
        "ssh report command",
    );
    let _ = ran;
    wait_until(
        || agent_on(&server.tree(), &pane).as_deref() == Some("claude:working"),
        "ssh pane agent",
    );
    rpc(
        &server.socket,
        "input.release",
        &format!(r#"{{"pane":"{pane}"}}"#),
    );
}

/// `ptyra report` writes nothing and exits 0 outside a pane.
#[test]
fn report_outside_a_pane_is_silent() {
    let out = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .args(["report", "claude", "working"])
        .env_remove("PTYRA_REPORT")
        .env_remove("PTYRA_TTY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("report");
    assert!(out.status.success(), "{out:?}");
    assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");

    let out = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .args(["report", "claude", "working"])
        .env("PTYRA_REPORT", "abc123")
        .env_remove("PTYRA_TTY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("report");
    assert!(out.status.success(), "{out:?}");
    assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
}

/// `ptyra hooks claude|codex|grok` print portable configuration.
#[test]
fn hooks_print_portable_config() {
    let claude = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .args(["hooks", "claude"])
        .output()
        .expect("hooks claude");
    assert!(claude.status.success(), "{claude:?}");
    let text = String::from_utf8_lossy(&claude.stdout);
    for needle in [
        "UserPromptSubmit",
        "PreToolUse",
        "Notification",
        "Stop",
        "SessionEnd",
        "PTYRA_REPORT",
        "/dev/tty",
        "printf",
        "claude;working",
        "claude;blocked",
        "claude;done",
        "claude;clear",
    ] {
        assert!(
            text.contains(needle),
            "claude hooks missing {needle}: {text}"
        );
    }
    assert!(
        !text.contains("settings.json") || text.contains("paste"),
        "{text}"
    );
    let config: serde_json::Value = serde_json::from_str(&text).expect("claude json");
    let prompt = &config["hooks"]["UserPromptSubmit"][0]["hooks"];
    assert!(prompt[0]["command"]
        .as_str()
        .unwrap()
        .contains("claude;working"));
    assert_eq!(
        prompt[1]["command"],
        "[ -n \"$PTYRA_HOOK\" ] && \"$PTYRA_HOOK\" hook claude watch \"$PPID\" || true"
    );
    let stop = config["hooks"]["Stop"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    for (event, state) in [
        (
            r#"{"background_tasks":[{"status":"running"}]}"#,
            "background",
        ),
        (r#"{"background_tasks":[]}"#, "done"),
        ("{}", "done"),
        ("", "done"),
        (
            r#"{"reply":"\"background_tasks\":[{","background_tasks":[]}"#,
            "done",
        ),
    ] {
        assert_eq!(run_hook(stop, event), format!("claude;{state}"), "{event}");
    }
    // An idle reminder or a sign-in notice is not the agent waiting on the human.
    assert_eq!(
        config["hooks"]["Notification"][0]["matcher"],
        "permission_prompt,elicitation_dialog,elicitation_url_dialog",
        "{text}"
    );
    assert!(
        config["hooks"]["PermissionRequest"][0]["hooks"][0]["command"]
            .as_str()
            .is_some_and(|c| c.contains("claude;blocked")),
        "{text}"
    );

    let codex = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .args(["hooks", "codex"])
        .output()
        .expect("hooks codex");
    assert!(codex.status.success(), "{codex:?}");
    let codex_config: serde_json::Value =
        serde_json::from_slice(&codex.stdout).expect("codex json");
    let hook = |event: &str| {
        codex_config["hooks"][event][0]["hooks"][0]["command"]
            .as_str()
            .unwrap_or_else(|| panic!("codex hooks missing {event}: {codex_config}"))
    };
    for (event, input, state) in [
        ("SessionStart", "{}", "idle"),
        ("UserPromptSubmit", "{}", "working"),
        ("PreToolUse", r#"{"tool_name":"Bash"}"#, "working"),
        (
            "PreToolUse",
            r#"{"tool_name":"Bash","tool_input":{"command":"\"tool_name\":\"request_user_input\""}}"#,
            "working",
        ),
        (
            "PreToolUse",
            r#"{"tool_name":"request_user_input"}"#,
            "blocked",
        ),
        (
            "PreToolUse",
            r#"{"tool_name":"request_user_input_async"}"#,
            "blocked",
        ),
        // The first waits for its answer. The second returns while its question is open.
        (
            "PostToolUse",
            r#"{"tool_name":"request_user_input"}"#,
            "working",
        ),
        (
            "PostToolUse",
            r#"{"tool_name":"request_user_input_async"}"#,
            "blocked",
        ),
        ("PermissionRequest", "{}", "blocked"),
        ("Stop", "{}", "done"),
        ("Stop", r#"{"transcript_path":"/nowhere"}"#, "done"),
        ("Interrupt", "{}", "idle"),
        ("SessionEnd", "{}", "clear"),
    ] {
        let sent = run_hook(hook(event), input);
        assert_eq!(sent, format!("codex;{state}"), "{event} {input}");
    }

    // A question is open at the end of a turn until a user message follows it.
    let item = |payload: &str| format!(r#"{{"type":"response_item","payload":{{{payload}}}}}"#);
    let user = item(r#""type":"message","role":"user""#);
    let ask = item(r#""type":"function_call","name":"request_user_input_async""#);
    let reply = item(r#""type":"message","role":"assistant""#);
    let quoted = item(
        r#""type":"function_call_output","output":"\"type\":\"function_call\",\"name\":\"request_user_input_async\"""#,
    );
    let dir = scratch("codex transcript");
    fs::create_dir_all(&dir).unwrap();
    let transcript = dir.join("rollout.jsonl");
    let event = serde_json::json!({"transcript_path": transcript, "last_assistant_message": "x"});
    for (lines, state) in [
        (vec![&user, &reply], "done"),
        (vec![&user, &ask, &reply], "blocked"),
        (vec![&user, &ask, &user, &reply], "done"),
        (vec![&user, &quoted, &reply], "done"),
    ] {
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        fs::write(&transcript, &text).unwrap();
        let sent = run_hook(hook("Stop"), &event.to_string());
        assert_eq!(sent, format!("codex;{state}"), "{text}");
    }

    let grok = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .args(["hooks", "grok"])
        .output()
        .expect("hooks grok");
    assert!(grok.status.success(), "{grok:?}");
    let config: serde_json::Value = serde_json::from_slice(&grok.stdout).expect("grok json");
    let waits = &config["hooks"]["Notification"][0];
    assert_eq!(waits["matcher"], "permission_prompt|elicitation_dialog");
    let command = waits["hooks"][0]["command"].as_str().unwrap();
    assert_eq!(run_hook(command, "{}"), "grok;blocked");

    let claude_stop = &config_claude_hooks(&text);
    assert!(
        claude_stop[1]["command"]
            .as_str()
            .is_some_and(|c| c.contains("hook claude reply") && c.contains("PTYRA_HOOK")),
        "{text}"
    );
    let claude: serde_json::Value = serde_json::from_str(&text).expect("claude json");
    let question = &claude["hooks"]["PermissionRequest"][0]["hooks"][1];
    assert_eq!(question["timeout"], 610, "{text}");
    assert!(
        question["command"]
            .as_str()
            .is_some_and(|c| c.contains("hook claude question")),
        "{text}"
    );
    assert!(
        codex_config["hooks"]["Stop"][0]["hooks"][1]["command"]
            .as_str()
            .is_some_and(|c| c.contains("hook codex reply")),
        "{codex_config}"
    );
    assert!(
        codex_config["hooks"]["PermissionRequest"][0]["hooks"][1]["command"]
            .as_str()
            .is_some_and(|c| c.contains("hook codex alert")),
        "{codex_config}"
    );
    assert!(
        config["hooks"]["Stop"][0]["hooks"][1]["command"]
            .as_str()
            .is_some_and(|c| c.contains("hook grok reply")),
        "{config}"
    );
    assert!(
        config["hooks"]["Notification"][0]["hooks"][1]["command"]
            .as_str()
            .is_some_and(|c| c.contains("hook grok alert")),
        "{config}"
    );
}

fn config_claude_hooks(text: &str) -> serde_json::Value {
    let config: serde_json::Value = serde_json::from_str(text).expect("claude json");
    config["hooks"]["Stop"][0]["hooks"].clone()
}

#[test]
fn codex_config_keeps_every_group() {
    let config = ptyra::report::codex_config();
    assert!(config.contains("matcher=\"Bash\""), "{config}");
    for group in ptyra::report::codex_hooks()["PreToolUse"]
        .as_array()
        .unwrap()
    {
        for hook in group["hooks"].as_array().unwrap() {
            assert!(config.contains(&hook["command"].to_string()), "{config}");
        }
    }
}

#[test]
fn the_state_report_still_goes_out() {
    for agent in ["claude", "codex", "grok"] {
        let out = Command::new(env!("CARGO_BIN_EXE_ptyra"))
            .args(["hooks", agent])
            .output()
            .unwrap();
        let config: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(config["hooks"]["PreToolUse"].as_array().unwrap().len(), 2);
        let command = config["hooks"]["PreToolUse"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        assert_eq!(
            run_hook(
                command,
                r#"{"tool_name":"Bash","tool_input":{"command":"git push --force"}}"#
            ),
            format!("{agent};working")
        );
    }
}

/// Local panes get `PTYRA_HOOK`. An ssh pane does not.
#[test]
fn local_pane_gets_ptyra_hook_and_ssh_does_not() {
    let server = Server::start("hook-env");
    let path = server.dir.join("hook-path");
    server.run(&format!("printenv PTYRA_HOOK > {}", path.display()));
    wait_until(|| path.exists(), "local PTYRA_HOOK");
    let hook = fs::read_to_string(&path).unwrap();
    assert!(
        hook.trim().ends_with("ptyra") || hook.contains("ptyra"),
        "{hook:?}"
    );

    let fake = scratch("ssh-hook-bin");
    let bin = fake.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let ssh = bin.join("ssh");
    fs::write(
        &ssh,
        "#!/bin/sh\nfor last; do :; done\nexec /bin/sh -c \"$last\"\n",
    )
    .unwrap();
    chmod_x(&ssh);
    let path_env = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let server = Server::start_with(
        "ssh-hook",
        &[("PATH", path_env.as_str()), ("SHELL", "/bin/zsh")],
    );
    let created = server.rpc("pane.create", r#"{"ssh":["fake-host"]}"#);
    let pane = id_of(&created);
    wait_pane_prompt(&server, &pane);
    let out = server.dir.join("ssh-hook");
    run_on_pane(
        &server.socket,
        &pane,
        &format!("printenv PTYRA_HOOK > {} || true", out.display()),
    );
    wait_until(|| out.exists(), "ssh PTYRA_HOOK file");
    let remote = fs::read_to_string(&out).unwrap();
    assert!(
        remote.trim().is_empty(),
        "ssh pane exported PTYRA_HOOK: {remote:?}"
    );
}

/// Runs one hook command with `input` on stdin and returns the `name;state` it reports.
fn run_hook(command: &str, input: &str) -> String {
    let mut child = Command::new("sh")
        .args(["-c", command])
        .env("PTYRA_REPORT", "token")
        .env("PTYRA_TTY", "/dev/stdout")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // A hook that reads no input may exit first.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    text.strip_prefix("\x1b]7701;token;")
        .and_then(|rest| rest.strip_suffix('\x07'))
        .unwrap_or_else(|| panic!("{text:?}"))
        .to_owned()
}

struct Server {
    child: Child,
    socket: String,
    state: PathBuf,
    dir: PathBuf,
}

impl Server {
    fn start(name: &str) -> Self {
        Self::start_with(name, &[])
    }

    fn start_with(name: &str, extra: &[(&str, &str)]) -> Self {
        let dir = scratch(name);
        let state = dir.join("state");
        let socket = format!(
            "{}/ptyra-m44-{name}-{}.sock",
            temp::dir().display(),
            std::process::id()
        );
        let _ = fs::remove_file(&socket);
        let mut command = Command::new(env!("CARGO_BIN_EXE_ptyra"));
        command
            .arg("serve")
            .env("SHELL", "/bin/zsh")
            .env("PTYRA_SKIP_USER_RC", "1")
            .env("PTYRA_GRID_DIR", temp::dir())
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", &state)
            // Set when the tests run inside a ptyra pane.
            .env_remove("PTYRA_HOOK")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        for (key, value) in extra {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("serve");
        let mut first = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        wait_until(|| Path::new(&socket).exists(), "control socket");
        Self {
            child,
            socket,
            state,
            dir,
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
        rpc(&self.socket, method, params)
    }

    fn run(&self, command: &str) -> String {
        run_on(&self.socket, command)
    }

    fn run_nowait(&self, command: &str) -> String {
        let params = serde_json::json!({"command": command, "wait": false});
        let mut ran = String::new();
        wait_until(
            || {
                ran = rpc(&self.socket, "block.run", &params.to_string());
                ran.contains("\"result\"")
            },
            &format!("block.run {command}"),
        );
        ran
    }

    fn tree(&self) -> String {
        let attached = self.rpc("view.attach", "{}");
        let client = id_of(&attached);
        self.rpc("view.frame", &format!(r#"{{"client":"{client}"}}"#))
    }

    fn token(&self) -> String {
        let path = self.dir.join("token");
        self.run(&format!("printenv PTYRA_REPORT > {}", path.display()));
        wait_until(|| path.exists(), "token file");
        fs::read_to_string(&path).unwrap().trim().to_string()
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

fn run_on(socket: &str, command: &str) -> String {
    let params = serde_json::json!({"command": command, "wait": true, "timeout": 20000});
    let mut ran = String::new();
    wait_until(
        || {
            ran = rpc(socket, "block.run", &params.to_string());
            ran.contains("\"result\"")
        },
        &format!("block.run {command}"),
    );
    rpc(socket, "input.release", "{}");
    ran
}

fn run_on_pane(socket: &str, pane: &str, command: &str) -> String {
    let params =
        serde_json::json!({"pane": pane, "command": command, "wait": true, "timeout": 20000});
    let mut ran = String::new();
    wait_until(
        || {
            ran = rpc(socket, "block.run", &params.to_string());
            ran.contains("\"result\"")
        },
        &format!("block.run {command}"),
    );
    rpc(socket, "input.release", &format!(r#"{{"pane":"{pane}"}}"#));
    ran
}

fn pane_token(server: &Server, pane: &str) -> String {
    let path = server.dir.join(format!("token-{pane}"));
    run_on_pane(
        &server.socket,
        pane,
        &format!("printenv PTYRA_REPORT > {}", path.display()),
    );
    wait_until(|| path.exists(), "pane token file");
    fs::read_to_string(&path).unwrap().trim().to_string()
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
    let pattern = "\"id\":\"";
    let start = text.find(pattern).unwrap_or_else(|| panic!("{text}")) + pattern.len();
    let end = text[start..].find('"').expect("end") + start;
    text[start..end].to_string()
}

fn cursor_of(text: &str) -> u64 {
    let value: serde_json::Value = serde_json::from_str(text).unwrap();
    value["result"]["cursor"].as_u64().unwrap_or(0)
}

fn agent_of(frame: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(frame).ok()?;
    let tree = value["result"]["tree"].as_array()?;
    agent_from_row(tree.first()?)
}

fn agent_on(frame: &str, pane: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(frame).ok()?;
    let tree = value["result"]["tree"].as_array()?;
    tree.iter()
        .find(|row| row["id"].as_str() == Some(pane))
        .and_then(agent_from_row)
}

fn agent_from_row(row: &serde_json::Value) -> Option<String> {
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

fn chmod_x(path: &Path) {
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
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
    while start.elapsed() < Duration::from_secs(20) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m44-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;
