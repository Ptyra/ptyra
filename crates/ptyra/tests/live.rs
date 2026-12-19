use ptyra::{Live, Wait};

#[test]
fn a_prompt_holds_the_line_until_enter_and_records_the_exit() {
    let mut live = Live::new();
    assert!(!live.editor_open(false, false));
    assert_eq!(live.handle_key("ls", false, false), b"ls");
    assert_eq!(live.status(false, false), "raw");

    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    assert!(live.editor_open(false, false));
    assert_eq!(live.handle_key("ls", false, false), b"");
    assert_eq!(live.pending(), "ls");
    assert_eq!(live.handle_key("\u{7f}", false, false), b"");
    assert_eq!(live.pending(), "l");
    assert_eq!(live.handle_key("s", false, false), b"");
    assert_eq!(live.status(false, false), "edit ls");
    assert_eq!(live.handle_key("\r", false, false), b"ls\n");
    assert_eq!(live.pending(), "");

    live.feed(b"\x1b]133;C\x07");
    assert!(!live.editor_open(false, false));
    assert_eq!(live.handle_key("x", false, false), b"x");
    assert_eq!(live.status(false, false), "running ls");

    live.feed(b"\x1b]133;D;1\x07");
    assert_eq!(live.status(false, false), "done exit 1");
}

// Keys typed after Enter but before the shell reports the command started
// (133;C) are type-ahead for that command. They go to the PTY, as in any
// terminal, and never sit in the editor after it closes.
#[test]
fn keys_after_enter_reach_the_command_before_it_starts() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    live.handle_key("read v", false, false);
    assert_eq!(live.handle_key("\r", false, false), b"read v\n");
    assert_eq!(live.handle_key("abc", false, false), b"abc");
    assert_eq!(live.pending(), "");
    live.feed(b"\x1b]133;C\x07");
    assert_eq!(live.handle_key("\r", false, false), b"\r");
    assert_eq!(live.pending(), "");
}

// A line the shell read as raw type-ahead starts without the editor's Enter.
// Keys the editor held until 133;C are type-ahead for that command: feed hands
// them back to be written, and nothing stays pending.
#[test]
fn keys_held_when_the_command_starts_go_to_the_command() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    assert_eq!(live.handle_key("x", false, false), b"");
    assert_eq!(live.feed(b"\x1b]133;C\x07"), b"x");
    assert_eq!(live.pending(), "");
    assert_eq!(live.feed(b"more output"), b"");
}

#[test]
fn tab_and_escape_yield_the_partial_line_to_the_shell() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    live.handle_key("ec", false, false);
    assert_eq!(live.handle_key("\t", false, false), b"ec\t");
    assert_eq!(live.pending(), "");
    live.handle_key("vi", false, false);
    assert_eq!(live.handle_key("\x1b", false, false), b"vi\x1b");
}

#[test]
fn block_run_writes_the_command_and_a_dirty_line_does_not() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    let (response, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"block.run","params":{"command":"echo hi"}}"#,
        false,
        false,
    );
    assert_eq!(bytes, b"echo hi\n");
    assert!(
        response.contains("\"command_typed\":\"echo hi\""),
        "{response}"
    );

    live.feed(b"\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07\x1b]133;B\x07");
    let (response, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"block.get","params":{"id":"1"}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(response.contains("\"state\":\"finished\""), "{response}");
    assert!(response.contains("\"exit_code\":0"), "{response}");

    live.handle_key("echo", false, false);
    let (response, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"block.run","params":{"command":"ls"}}"#,
        false,
        false,
    );
    assert!(response.contains("Busy"), "{response}");
    assert!(bytes.is_empty());

    let (response, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":4,"method":"resize","params":{"cols":3,"rows":3}}"#,
        false,
        false,
    );
    assert!(response.contains("Rejected"), "{response}");
    assert!(bytes.is_empty());
}

#[test]
fn finished_commands_stay_in_the_history() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    live.handle_key("ls", false, false);
    assert_eq!(live.handle_key("\r", false, false), b"ls\n");
    live.feed(b"\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07\x1b]133;B\x07");
    live.handle_key("pwd", false, false);
    assert_eq!(live.handle_key("\r", false, false), b"pwd\n");
    live.feed(b"\x1b]133;C\x07\x1b]133;D;2\x07");

    let lines = live.history(3);
    for (line, prefix) in [
        (&lines[0], "1  ls  exit 0  "),
        (&lines[1], "2  pwd  failed 2  "),
    ] {
        line.strip_prefix(prefix)
            .and_then(|s| s.strip_suffix("ms  client  native"))
            .expect("history row")
            .parse::<u64>()
            .expect("duration in milliseconds");
    }
    assert!(lines.len() <= 3);

    let (listed, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"block.list","params":{}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(listed.contains("\"command_typed\":\"ls\""), "{listed}");
    assert!(listed.contains("\"command_typed\":\"pwd\""), "{listed}");
    assert!(listed.contains("\"exit_code\":2"), "{listed}");
}

#[test]
fn rerun_repeats_the_typed_command_in_its_directory() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]7;file://host/home/proj\x07\x1b]133;B\x07");
    live.handle_key("ls", false, false);
    assert_eq!(live.handle_key("\r", false, false), b"ls\n");
    live.feed(b"\x1b]133;C\x07\x1b]133;D;1\x07");

    let request = r#"{"jsonrpc":"2.0","id":1,"method":"block.rerun","params":{"id":"1"}}"#;
    let (closed, bytes) = live.call(request, false, false);
    assert!(closed.contains("Busy"), "{closed}");
    assert!(bytes.is_empty());

    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    let (again, bytes) = live.call(request, false, false);
    assert!(again.contains("\"command_typed\":\"ls\""), "{again}");
    assert_eq!(bytes, b"cd '/home/proj' && ls\n");

    live.feed(b"\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07\x1b]133;B\x07");
    live.handle_key("x", false, false);
    let (busy, bytes) = live.call(request, false, false);
    assert!(busy.contains("Busy"), "{busy}");
    assert!(bytes.is_empty());
    assert_eq!(live.pending(), "x");
}

#[test]
fn an_open_ask_is_shown_and_keys_do_not_answer_it() {
    let mut live = ptyra::Bus::open();
    let pane = live.primary().to_owned();
    live.feed(&pane, b"\x1b]133;A\x07\x1b]133;B\x07");
    let (opened, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"ask.open","params":{"prompt":"Ship it?"}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(opened.contains("\"prompt\":\"Ship it?\""), "{opened}");
    assert_eq!(live.status(false, false), "ask Ship it?");
    assert_eq!(live.handle_key("y", false, false), b"");
    assert_eq!(live.handle_key("\r", false, false), b"");

    let (busy, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"block.run","params":{"command":"echo no"}}"#,
        false,
        false,
    );
    assert!(busy.contains("Busy"), "{busy}");
    assert!(bytes.is_empty());

    let (answered, bytes) = human::answer(&mut live, r#"{"id":"1","choice":"yes"}"#);
    assert!(bytes.is_empty());
    assert!(answered.contains("\"choice\":\"yes\""), "{answered}");
    assert_eq!(live.status(false, false), "edit");

    let pane = live.primary().to_owned();
    live.feed(&pane, b"\x1b]133;C\x07");
    let (again, _) = live.call(
        r#"{"jsonrpc":"2.0","id":4,"method":"ask.open","params":{"prompt":"Again?"}}"#,
        false,
        false,
    );
    assert!(again.contains("Again?"), "{again}");
    assert_eq!(live.handle_key("x", false, false), b"x");
    assert_eq!(live.status(false, false), "ask Again?");
}

#[test]
fn wait_for_finishes_on_the_marker_and_not_on_screen_text() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    live.handle_key("ls", false, false);
    assert_eq!(live.handle_key("\r", false, false), b"ls\n");
    live.feed(b"\x1b]133;C\x07");

    let request = r#"{"jsonrpc":"2.0","id":7,"method":"pane.wait_for","params":{"until":"block","block_id":"1"}}"#;
    let ptyra::Wait::Pending(pending) = live.start_wait(request, false, false).unwrap().unwrap()
    else {
        panic!("expected a pending wait");
    };
    live.feed(b"finished\n");
    assert!(live.poll_wait(&pending, false, false).is_none());
    let timed = live
        .start_wait(
            r#"{"jsonrpc":"2.0","id":6,"method":"pane.wait_for","params":{"until":"block","block_id":"1","timeout":0}}"#,
            false,
            false,
        )
        .unwrap()
        .unwrap_err();
    assert!(timed.contains("Timeout"), "{timed}");
    assert_eq!(live.status(false, false), "running ls");

    live.feed(b"\x1b]133;D;0\x07");
    let ready = live.poll_wait(&pending, false, false).unwrap();
    assert!(ready.contains("\"ready\":true"), "{ready}");
    assert!(ready.contains("\"exit_code\":0"), "{ready}");
    assert!(pending.timed_out().contains("Timeout"));

    let prompt = r#"{"jsonrpc":"2.0","id":8,"method":"pane.wait_for","params":{"until":"prompt","timeout":0}}"#;
    let waiting = live.start_wait(prompt, false, false).unwrap().unwrap_err();
    assert!(waiting.contains("Timeout"), "{waiting}");
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    let back = live.start_wait(prompt, false, false).unwrap().unwrap();
    let ptyra::Wait::Ready(back) = back else {
        panic!("prompt is open");
    };
    assert!(back.contains("\"until\":\"prompt\""), "{back}");

    let rejected = live
        .start_wait(
            r#"{"jsonrpc":"2.0","id":9,"method":"pane.wait_for","params":{"until":"regex"}}"#,
            false,
            false,
        )
        .unwrap()
        .unwrap_err();
    assert!(rejected.contains("Rejected"), "{rejected}");
    assert!(live
        .start_wait(
            r#"{"jsonrpc":"2.0","id":1,"method":"block.run","params":{"command":"ls"}}"#,
            false,
            false,
        )
        .is_none());
}

#[test]
fn send_keys_reaches_a_running_program_and_stops_for_an_ask() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    let keys = r#"{"jsonrpc":"2.0","id":1,"method":"pane.send_keys","params":{"keys":"hi"}}"#;
    let (at_prompt, bytes) = live.call(keys, false, false);
    assert!(at_prompt.contains("Busy"), "{at_prompt}");
    assert!(bytes.is_empty());
    assert_eq!(live.pending(), "");

    live.handle_key("ls", false, false);
    assert_eq!(live.handle_key("\r", false, false), b"ls\n");
    live.feed(b"\x1b]133;C\x07");
    let (held, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"pane.send_keys","params":{"keys":"x"}}"#,
        false,
        false,
    );
    assert!(held.contains("Busy"), "{held}");
    assert!(bytes.is_empty());
    let (acquired, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"input.acquire","params":{}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(!acquired.contains("Busy"), "{acquired}");
    let (sent, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":4,"method":"pane.send_keys","params":{"keys":"x"}}"#,
        false,
        false,
    );
    assert!(!sent.contains("Busy"), "{sent}");
    assert_eq!(bytes, b"x");
    assert_eq!(live.handle_key("z", false, false), b"");
    live.call(
        r#"{"jsonrpc":"2.0","id":5,"method":"input.release","params":{}}"#,
        false,
        false,
    );

    live.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"ask.open","params":{"prompt":"Stop?"}}"#,
        false,
        false,
    );
    let (blocked, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":4,"method":"pane.send_keys","params":{"keys":"y"}}"#,
        false,
        false,
    );
    assert!(blocked.contains("Busy"), "{blocked}");
    assert!(bytes.is_empty());
    assert_eq!(live.handle_key("z", false, false), b"z");
}

#[test]
fn an_occupant_is_blocked_only_while_its_ask_is_open() {
    let mut live = ptyra::Bus::open();
    let start = r#"{"jsonrpc":"2.0","id":1,"method":"occupant.start","params":{"name":"codex","command":"sleep 30"}}"#;
    let closed = live.start_wait(start, false, false).unwrap().unwrap_err();
    assert!(closed.contains("Busy"), "{closed}");

    let pane = live.primary().to_owned();
    live.feed(&pane, b"\x1b]133;A\x07\x1b]133;B\x07");
    let bad = live
        .start_wait(
            r#"{"jsonrpc":"2.0","id":2,"method":"occupant.start","params":{"name":"Codex","command":"sleep 30"}}"#,
            false,
            false,
        )
        .unwrap()
        .unwrap_err();
    assert!(bad.contains("Rejected"), "{bad}");

    let Wait::Pending(pending) = live.start_wait(start, false, false).unwrap().unwrap() else {
        panic!("start waits for a report");
    };
    let (listed, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":12,"method":"occupant.list","params":{}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(listed.contains("\"state\":\"unknown\""), "{listed}");
    let again = live.start_wait(start, false, false).unwrap().unwrap_err();
    assert!(again.contains("Rejected"), "{again}");
    let ready = live.poll_wait(&pending, false, false);
    assert!(ready.is_none(), "{ready:?}");

    let (reported, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"occupant.report_state","params":{"name":"codex","state":"working"}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(reported.contains("\"state\":\"working\""), "{reported}");
    let done = live.poll_wait(&pending, false, false).unwrap();
    assert!(done.contains("working"), "{done}");

    let (lied, _) = live.call(
        r#"{"jsonrpc":"2.0","id":4,"method":"occupant.report_state","params":{"name":"codex","state":"blocked"}}"#,
        false,
        false,
    );
    assert!(lied.contains("\"state\":\"unknown\""), "{lied}");
    assert!(!lied.contains("\"state\":\"blocked\""), "{lied}");

    live.call(
        r#"{"jsonrpc":"2.0","id":5,"method":"occupant.report_state","params":{"name":"codex","state":"idle"}}"#,
        false,
        false,
    );
    let (opened, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":6,"method":"ask.open","params":{"prompt":"Ship it?","occupant":"codex"}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(opened.contains("\"prompt\":\"Ship it?\""), "{opened}");
    let (listed, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":7,"method":"occupant.list","params":{}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(listed.contains("\"state\":\"blocked\""), "{listed}");

    live.call(
        r#"{"jsonrpc":"2.0","id":8,"method":"occupant.report_state","params":{"name":"codex","state":"idle"}}"#,
        false,
        false,
    );
    let (still, _) = live.call(
        r#"{"jsonrpc":"2.0","id":9,"method":"occupant.list","params":{}}"#,
        false,
        false,
    );
    assert!(still.contains("\"state\":\"blocked\""), "{still}");

    human::answer(&mut live, r#"{"id":"1","choice":"yes"}"#);
    let (after, _) = live.call(
        r#"{"jsonrpc":"2.0","id":11,"method":"occupant.list","params":{}}"#,
        false,
        false,
    );
    assert!(after.contains("\"state\":\"idle\""), "{after}");
    assert!(!after.contains("\"state\":\"blocked\""), "{after}");
}

#[test]
fn pane_read_returns_the_screen_and_the_dirty_line() {
    let mut live = Live::new();
    live.note_screen("alpha\nbeta");
    let (read, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"pane.read","params":{"target":"live"}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(
        read.contains("alpha\\nbeta") || read.contains("alpha\nbeta"),
        "{read}"
    );

    let (blocked, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"pane.read","params":{"target":"block","block_id":"1"}}"#,
        false,
        false,
    );
    assert!(blocked.contains("Rejected"), "{blocked}");
    assert!(bytes.is_empty());

    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    live.handle_key("hi", false, false);
    let (pending, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"pane.pending_input","params":{}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(pending.contains("\"pending\":\"hi\""), "{pending}");
}

#[test]
fn mouse_and_alt_screen_hide_the_editor() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07");
    assert!(!live.editor_open(true, false));
    assert!(!live.editor_open(false, true));
    assert_eq!(live.handle_key("q", true, false), b"q");
    assert_eq!(live.status(true, false), "alt");
    assert_eq!(live.status(false, true), "mouse");
}

#[test]
fn chunked_editing_and_finished_duration() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    assert_eq!(
        live.handle_key("echo hx\x7fello\r", false, false),
        b"echo hello\n"
    );
    live.feed(b"\x1b]133;C\x07\x1b]133;D;0\x07");
    let row = &live.history(1)[0];
    assert!(row.starts_with("1  echo hello  exit 0  "), "{row}");
    assert!(row.contains("ms  client"));
}

#[test]
fn escape_sequence_yields_together_and_history_is_single_line() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    assert_eq!(
        live.handle_key("abc\x1b[1;5D", false, false),
        b"abc\x1b[1;5D"
    );
    assert!(!live.history(1)[0].contains(char::is_control));
}

#[test]
fn view_paste_uses_pane_mode_without_submitting() {
    let mut bus = ptyra::Bus::open();
    let pane = bus.primary().to_owned();
    bus.feed(&pane, b"\x1b]133;A\x07\x1b]133;B\x07");
    let request = r#"{"jsonrpc":"2.0","method":"view.input","id":1,"params":{"paste":"a\nb"}}"#;
    let attached = human::attach(&mut bus);
    let mut value: serde_json::Value = serde_json::from_str(request).unwrap();
    value["params"] =
        serde_json::from_str(&view::params(&attached, &value["params"].to_string())).unwrap();
    let request = &value.to_string();
    assert_eq!(bus.call(request, false, false).1, b"a\nb");
    bus.note_vt(
        &pane,
        ptyra::VtState {
            bracketed: true,
            ..Default::default()
        },
    );
    assert_eq!(bus.call(request, false, false).1, b"\x1b[200~a\nb\x1b[201~");
}

#[path = "support/view.rs"]
mod view;

#[path = "support/human.rs"]
mod human;
