use std::time::Duration;

use ptyra::{Bus, Wait};

fn prompt(bus: &mut Bus, pane: &str) {
    bus.feed(pane, b"\x1b]133;A\x07\x1b]133;B\x07");
}

fn running(bus: &mut Bus, pane: &str, command: &str) {
    prompt(bus, pane);
    let _ = bus.handle_key_on(pane, command, false, false);
    let _ = bus.handle_key_on(pane, "\r", false, false);
    bus.feed(pane, b"\x1b]133;C\x07");
}

#[test]
fn workspace_list_and_create() {
    let mut bus = Bus::open();
    let (listed, bytes) = bus.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"workspace.list","params":{}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(listed.contains("\"name\":\"local\""), "{listed}");
    let keyboard = bus.keyboard().map(str::to_string);

    let (created, bytes) = bus.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"workspace.create","params":{"name":"notes"}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(created.contains("notes"), "{created}");
    let (again, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"workspace.list","params":{}}"#,
        false,
        false,
    );
    assert!(again.contains("\"name\":\"notes\""), "{again}");
    assert_eq!(bus.keyboard().map(str::to_string), keyboard);
}

#[test]
fn pane_split_takes_a_direction_and_does_not_move_the_keyboard() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    let (missing, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"pane.split","params":{{"pane":"{pane}"}}}}"#
        ),
        false,
        false,
    );
    assert!(missing.contains("Rejected"), "{missing}");

    let (split, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"pane.split","params":{{"pane":"{pane}","direction":"right","cwd":"/tmp/work"}}}}"#
        ),
        false,
        false,
    );
    assert!(bytes.is_empty(), "{bytes:?}");
    assert!(split.contains("\"id\":"), "{split}");
    assert_eq!(bus.keyboard(), Some(pane.as_str()));
    let (listed, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"pane.list","params":{}}"#,
        false,
        false,
    );
    assert!(listed.contains("/tmp/work"), "{listed}");
    assert!(listed.contains(&pane), "{listed}");

    let (created, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":4,"method":"pane.create","params":{}}"#,
        false,
        false,
    );
    assert!(created.contains("\"id\":"), "{created}");
    assert_eq!(bus.keyboard(), Some(pane.as_str()));

    let child = created
        .split("\"id\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_string();
    let (closed, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":5,"method":"pane.close","params":{{"pane":"{child}"}}}}"#
        ),
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(!closed.contains("error"), "{closed}");
    let (after, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":6,"method":"pane.list","params":{}}"#,
        false,
        false,
    );
    assert!(!after.contains(&format!("\"id\":\"{child}\"")), "{after}");
    assert_eq!(bus.keyboard(), Some(pane.as_str()));
}

#[test]
fn pane_read_live_is_the_screen_the_program_is_painting() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    bus.note_screen(&pane, "alpha\nbeta");
    let (read, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"pane.read","params":{{"pane":"{pane}","target":"live","raw_off":40}}}}"#
        ),
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(
        read.contains("alpha\\nbeta") || read.contains("alpha\nbeta"),
        "{read}"
    );
    assert!(!read.contains("\"raw_off\""), "{read}");

    prompt(&mut bus, &pane);
    bus.handle_key_on(&pane, "hi", false, false);
    let (pending, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"pane.pending_input","params":{{"pane":"{pane}"}}}}"#
        ),
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(pending.contains("\"pending\":\"hi\""), "{pending}");
}

#[test]
fn pane_read_block_honors_modes_and_scrollback_needs_an_offset() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    running(&mut bus, &pane, "cat");
    bus.feed(&pane, b"HEAD\r\nTAIL\r\n");
    bus.feed(&pane, b"TICK\r\nTICK\r\nDONE\r\n");
    bus.feed(&pane, b"\x1b]133;D;0\x07");
    bus.feed(&pane, b"after-d");
    bus.note_screen(&pane, "what the human sees");

    let (head, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"pane.read","params":{{"pane":"{pane}","target":"block","block_id":"1","mode":"head","max_bytes":4}}}}"#
        ),
        false,
        false,
    );
    assert!(head.contains("HEAD"), "{head}");
    assert!(!head.contains("TAIL"), "{head}");
    assert!(!head.contains("after-d"), "{head}");

    let (tail, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"block.get","params":{"id":"1","output":{"mode":"tail","max_bytes":5}}}"#,
        false,
        false,
    );
    assert!(tail.contains("DONE"), "{tail}");
    assert!(!tail.contains("HEAD"), "{tail}");
    assert!(!tail.contains("after-d"), "{tail}");

    let (range, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"block.get","params":{"id":"1","output":{"mode":"range","from":5,"to":9}}}"#,
        false,
        false,
    );
    assert!(range.contains("TAIL"), "{range}");
    assert!(!range.contains("after-d"), "{range}");

    let (collapsed, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":4,"method":"pane.read","params":{{"pane":"{pane}","target":"block","block_id":"1","mode":"collapsed","max_bytes":64}}}}"#
        ),
        false,
        false,
    );
    assert_eq!(collapsed.matches("TICK").count(), 1, "{collapsed}");
    assert!(collapsed.contains("DONE"), "{collapsed}");

    let (bare, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":5,"method":"pane.read","params":{"target":"scrollback"}}"#,
        false,
        false,
    );
    assert!(bare.contains("Rejected"), "{bare}");
    let (scrolled, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":6,"method":"pane.read","params":{{"pane":"{pane}","target":"scrollback","raw_off":0,"max_bytes":8}}}}"#
        ),
        false,
        false,
    );
    assert!(!scrolled.contains("what the human sees"), "{scrolled}");
    assert!(scrolled.contains("\"raw_off\":0"), "{scrolled}");
}

#[test]
fn wait_for_block_accepts_an_ack_and_send_keys_does_not_finish_it() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    running(&mut bus, &pane, "ls");
    let request = format!(
        r#"{{"jsonrpc":"2.0","id":7,"method":"pane.wait_for","params":{{"pane":"{pane}","until":"block","block_id":"1"}}}}"#
    );
    let Wait::Pending(pending) = bus.start_wait(&request, false, false).unwrap().unwrap() else {
        panic!("expected a pending wait");
    };
    bus.feed(&pane, b"ls\n");
    assert!(bus.poll_wait(&pending, false, false).is_none());

    bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"input.acquire","params":{{"pane":"{pane}"}}}}"#
        ),
        false,
        false,
    );
    let (sent, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"pane.send_keys","params":{{"pane":"{pane}","keys":"q"}}}}"#
        ),
        false,
        false,
    );
    assert!(sent.contains("\"sent\":true"), "{sent}");
    assert_eq!(bytes, b"q");
    assert!(bus.poll_wait(&pending, false, false).is_none());

    let (ack, ack_bytes) = bus.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"block.ack","params":{"id":"1"}}"#,
        false,
        false,
    );
    assert!(ack_bytes.is_empty());
    assert!(!ack.contains("error"), "{ack}");
    let ready = bus.poll_wait(&pending, false, false).unwrap();
    assert!(ready.contains("\"ready\":true"), "{ready}");
    assert!(ready.contains("\"state\":\"running\""), "{ready}");
}

#[test]
fn wait_for_exit_idle_and_regex_use_the_output_log() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    running(&mut bus, &pane, "slow");
    let exit = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"pane.wait_for","params":{{"pane":"{pane}","until":"exit"}}}}"#
    );
    let Wait::Pending(pending) = bus.start_wait(&exit, false, false).unwrap().unwrap() else {
        panic!("exit is not ready while the command runs");
    };
    bus.feed(&pane, b"still going\n");
    assert!(bus.poll_wait(&pending, false, false).is_none());
    bus.feed(&pane, b"\x1b]133;D;3\x07");
    let ready = bus.poll_wait(&pending, false, false).unwrap();
    assert!(ready.contains("\"until\":\"exit\""), "{ready}");
    assert!(ready.contains("\"exit_code\":3"), "{ready}");

    prompt(&mut bus, &pane);
    let _ = bus.start_wait(
        &format!(
            r#"{{"jsonrpc":"2.0","id":4,"method":"occupant.start","params":{{"pane":"{pane}","name":"codex","command":"sleep 30","timeout":60000}}}}"#
        ),
        false,
        false,
    );
    running(&mut bus, &pane, "noisy");
    let idle = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"pane.wait_for","params":{{"pane":"{pane}","until":"idle_ms","idle_ms":60000}}}}"#
    );
    let Wait::Pending(quiet) = bus.start_wait(&idle, false, false).unwrap().unwrap() else {
        panic!("fresh output is not a quiet period");
    };
    bus.call(
        r#"{"jsonrpc":"2.0","id":5,"method":"occupant.report_state","params":{"name":"codex","state":"idle"}}"#,
        false,
        false,
    );
    assert!(
        bus.poll_wait(&quiet, false, false).is_none(),
        "occupant idle is not a quiet output log"
    );
    bus.quiet_for(&pane, Duration::from_secs(60));
    let rested = bus.poll_wait(&quiet, false, false).unwrap();
    assert!(rested.contains("\"until\":\"idle_ms\""), "{rested}");

    bus.feed(&pane, b"\x1b]133;D;0\x07");
    running(&mut bus, &pane, "paint");
    bus.feed(&pane, b"\x1b[31mworld\x1b[0m");
    let raw = format!(
        r#"{{"jsonrpc":"2.0","id":6,"method":"pane.wait_for","params":{{"pane":"{pane}","until":"regex","pattern":"31m","timeout":0}}}}"#
    );
    let missed = bus.start_wait(&raw, false, false).unwrap().unwrap_err();
    assert!(missed.contains("Timeout"), "{missed}");
    let found = format!(
        r#"{{"jsonrpc":"2.0","id":7,"method":"pane.wait_for","params":{{"pane":"{pane}","until":"regex","pattern":"w.*d","timeout":0}}}}"#
    );
    let Wait::Ready(matched) = bus.start_wait(&found, false, false).unwrap().unwrap() else {
        panic!("derived text should match");
    };
    assert!(matched.contains("\"until\":\"regex\""), "{matched}");
    let nested = format!(
        r#"{{"jsonrpc":"2.0","id":8,"method":"pane.wait_for","params":{{"pane":"{pane}","until":"regex","pattern":"(a+)+b"}}}}"#
    );
    let rejected = bus.start_wait(&nested, false, false).unwrap().unwrap_err();
    assert!(rejected.contains("Rejected"), "{rejected}");
}

/// Long output: a tail is the end, and a wait sees text far into the output.
#[test]
fn a_long_block_reads_its_end_and_a_regex_sees_new_output() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    running(&mut bus, &pane, "echo NOW");
    let wait = |bus: &mut Bus, timeout: u64| {
        let request = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"pane.wait_for","params":{{"pane":"{pane}","until":"regex","pattern":"NOW","timeout":{timeout}}}}}"#
        );
        bus.start_wait(&request, false, false).unwrap()
    };
    let Ok(Wait::Pending(pending)) = wait(&mut bus, 60_000) else {
        panic!("the command line is not its output");
    };
    bus.feed(&pane, b"FIRST\r\n");
    for i in 0..200_000 {
        bus.feed(&pane, format!("line {i}\r\n").as_bytes());
        if i % 50_000 == 0 {
            assert!(bus.poll_wait(&pending, false, false).is_none());
        }
    }
    bus.feed(&pane, b"\x1b[31mN");
    assert!(bus.poll_wait(&pending, false, false).is_none());
    bus.feed(&pane, b"OW\x1b[0m\r\nLAST\r\n");
    assert!(bus.poll_wait(&pending, false, false).is_some());

    // The next prompt can arrive with the finish marker. It is not this command's output.
    bus.feed(&pane, b"\x1b]133;D;0\x07\x1b]133;A\x07next$ \x1b]133;B\x07");
    let mut read = |mode: &str| {
        let request = format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"block.get","params":{{"id":"1","output":{{"mode":"{mode}","max_bytes":12}}}}}}"#
        );
        bus.call(&request, false, false).0
    };
    let tail = read("tail");
    assert!(tail.contains("LAST") && !tail.contains("next$"), "{tail}");
    let head = read("head");
    assert!(head.contains("FIRST"), "{head}");
    assert!(
        wait(&mut bus, 0).is_ok(),
        "text printed before the wait counts"
    );
}

#[test]
fn block_run_wait_times_out_while_the_command_keeps_running() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    prompt(&mut bus, &pane);
    bus.handle_key_on(&pane, "x", false, false);
    let (dirty, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"block.run","params":{{"pane":"{pane}","command":"ls","wait":true}}}}"#
        ),
        false,
        false,
    );
    assert!(dirty.contains("Busy"), "{dirty}");
    assert!(bytes.is_empty());
    assert_eq!(bus.pending_on(&pane), "x");

    let request = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"block.run","params":{{"pane":"{pane}","command":"echo hi","wait":true,"timeout":60000}}}}"#
    );
    assert!(bus.start_wait(&request, false, false).unwrap().is_err());
    bus.handle_key_on(&pane, "\u{7f}", false, false);
    let Wait::Pending(pending) = bus.start_wait(&request, false, false).unwrap().unwrap() else {
        panic!("the submit should wait");
    };
    assert_eq!(bus.take_staged(), b"echo hi\n");
    let (again, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"block.run","params":{{"pane":"{pane}","command":"pwd"}}}}"#
        ),
        false,
        false,
    );
    assert!(again.contains("Busy"), "{again}");
    assert!(bytes.is_empty());

    bus.feed(&pane, b"\x1b]133;C\x07");
    let timed = bus.timeout_reply(&pending);
    assert!(timed.contains("\"state\":\"running\""), "{timed}");
    assert!(timed.contains("echo hi"), "{timed}");
    assert!(!timed.contains("aborted"), "{timed}");
    let (got, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":4,"method":"block.get","params":{"id":"1"}}"#,
        false,
        false,
    );
    assert!(got.contains("\"state\":\"running\""), "{got}");
}

#[test]
fn block_list_filters_by_pane_workspace_and_since() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    let workspace = bus.workspace().to_string();
    prompt(&mut bus, &pane);
    let _ = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"block.run","params":{{"pane":"{pane}","command":"ls"}}}}"#
        ),
        false,
        false,
    );
    bus.feed(&pane, b"\x1b]133;C\x07\x1b]133;D;2\x07");
    bus.call(
        r#"{"jsonrpc":"2.0","id":9,"method":"input.release","params":{}}"#,
        false,
        false,
    );
    prompt(&mut bus, &pane);
    let _ = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"block.run","params":{{"pane":"{pane}","command":"pwd"}}}}"#
        ),
        false,
        false,
    );
    let (since, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"block.list","params":{{"pane":"{pane}","since":1}}}}"#
        ),
        false,
        false,
    );
    assert!(since.contains("pwd"), "{since}");
    assert!(!since.contains("\"command_typed\":\"ls\""), "{since}");

    let (failed, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":4,"method":"block.list","params":{"filter":"failed"}}"#,
        false,
        false,
    );
    assert!(failed.contains("ls"), "{failed}");
    assert!(!failed.contains("pwd"), "{failed}");

    let (other, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":5,"method":"block.list","params":{"workspace":"w-missing"}}"#,
        false,
        false,
    );
    assert!(!other.contains("ls"), "{other}");
    let (here, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":6,"method":"block.list","params":{{"workspace":"{workspace}"}}}}"#
        ),
        false,
        false,
    );
    assert!(here.contains("ls"), "{here}");
    assert!(here.contains("pwd"), "{here}");
}

#[test]
fn rerun_submits_the_typed_command_in_that_directory() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    bus.feed(
        &pane,
        b"\x1b]133;A\x07\x1b]7;file://host/home/proj\x07\x1b]133;B\x07",
    );
    bus.handle_key_on(&pane, "ls", false, false);
    let _ = bus.handle_key_on(&pane, "\r", false, false);
    bus.feed(&pane, b"\x1b]133;C\x07\x1b]133;D;0\x07");
    prompt(&mut bus, &pane);
    let (again, bytes) = bus.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"block.rerun","params":{"id":"1"}}"#,
        false,
        false,
    );
    assert!(again.contains("\"command_typed\":\"ls\""), "{again}");
    assert_eq!(bytes, b"cd '/home/proj' && ls\n");
    assert!(
        !bytes.windows(4).any(|window| window == b"env "),
        "{bytes:?}"
    );
}

#[test]
fn occupant_start_waits_for_a_report_and_does_not_create_layout() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    let panes_before = bus.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"pane.list","params":{}}"#,
        false,
        false,
    );
    let keyboard = bus.keyboard().map(str::to_string);
    prompt(&mut bus, &pane);
    let start = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"occupant.start","params":{{"pane":"{pane}","name":"codex","command":"sleep 30","timeout":60000}}}}"#
    );
    let Wait::Pending(pending) = bus.start_wait(&start, false, false).unwrap().unwrap() else {
        panic!("start waits until a state is reported");
    };
    assert_eq!(bus.take_staged(), b"");
    assert_eq!(bus.keyboard().map(str::to_string), keyboard);
    let panes_after = bus.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"pane.list","params":{}}"#,
        false,
        false,
    );
    assert_eq!(
        panes_before.0.split("\"result\":").nth(1),
        panes_after.0.split("\"result\":").nth(1)
    );
    let (listed, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":4,"method":"occupant.list","params":{}}"#,
        false,
        false,
    );
    assert!(listed.contains("codex"), "{listed}");
    assert!(listed.contains("unknown"), "{listed}");
    let (second, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":5,"method":"occupant.list","params":{}}"#,
        false,
        false,
    );
    assert!(second.contains("codex"), "{second}");
    let again = bus.start_wait(&start, false, false).unwrap().unwrap_err();
    assert!(again.contains("Rejected"), "{again}");

    let (reported, bytes) = bus.call(
        r#"{"jsonrpc":"2.0","id":6,"method":"occupant.report_state","params":{"name":"codex","state":"working"}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(reported.contains("\"state\":\"working\""), "{reported}");
    let ready = bus.poll_wait(&pending, false, false).unwrap();
    assert!(ready.contains("working"), "{ready}");
    let (occupants, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":12,"method":"events.subscribe","params":{"filter":"occupants"}}"#,
        false,
        false,
    );
    assert!(occupants.contains("codex"), "{occupants}");
    assert!(occupants.contains("working"), "{occupants}");
    assert!(occupants.contains("snapshot"), "{occupants}");

    let zero = format!(
        r#"{{"jsonrpc":"2.0","id":7,"method":"occupant.start","params":{{"pane":"{pane}","name":"nova","command":"sleep 30","timeout":0}}}}"#
    );
    let timed = bus.start_wait(&zero, false, false).unwrap().unwrap_err();
    assert!(timed.contains("Timeout"), "{timed}");
    let (still, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":8,"method":"occupant.list","params":{}}"#,
        false,
        false,
    );
    assert!(still.contains("nova"), "{still}");
    assert!(still.contains("codex"), "{still}");
}

#[test]
fn an_occupant_leaves_the_list_when_its_process_exits() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    prompt(&mut bus, &pane);
    let start = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"occupant.start","params":{{"pane":"{pane}","name":"codex","command":"sleep 0.3","timeout":60000}}}}"#
    );
    assert!(bus.start_wait(&start, false, false).unwrap().is_ok());
    let list = r#"{"jsonrpc":"2.0","id":2,"method":"occupant.list","params":{}}"#;
    assert!(bus.call(list, false, false).0.contains("codex"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while bus.call(list, false, false).0.contains("codex") {
        assert!(std::time::Instant::now() < deadline, "still listed");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn an_ask_freezes_that_occupants_pane_and_the_answer_stays_off_the_pty() {
    let mut bus = Bus::open();
    let left = bus.primary().to_string();
    prompt(&mut bus, &left);
    let _ = bus.start_wait(
        &format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"occupant.start","params":{{"pane":"{left}","name":"codex","command":"sleep 30","timeout":60000}}}}"#
        ),
        false,
        false,
    );
    bus.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"occupant.report_state","params":{"name":"codex","state":"working"}}"#,
        false,
        false,
    );
    let (opened, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"ask.open","params":{{"pane":"{left}","prompt":"Ship it?","occupant":"codex"}}}}"#
        ),
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(opened.contains("Ship it?"), "{opened}");
    let (busy, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":4,"method":"block.run","params":{{"pane":"{left}","command":"echo no"}}}}"#
        ),
        false,
        false,
    );
    assert!(busy.contains("Busy"), "{busy}");
    assert!(bytes.is_empty());

    let (split, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":5,"method":"pane.split","params":{{"pane":"{left}","direction":"below"}}}}"#
        ),
        false,
        false,
    );
    let right = split
        .split("\"id\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_string();
    prompt(&mut bus, &right);
    let (other, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":6,"method":"block.run","params":{{"pane":"{right}","command":"echo yes"}}}}"#
        ),
        false,
        false,
    );
    assert!(other.contains("echo yes"), "{other}");
    assert_eq!(bytes, b"echo yes\n");
    assert_eq!(bus.keyboard(), Some(left.as_str()));

    let (focus, focus_bytes) = bus.call(
        r#"{"jsonrpc":"2.0","id":7,"method":"focus","params":{}}"#,
        false,
        false,
    );
    assert!(focus.contains("Rejected"), "{focus}");
    assert!(focus_bytes.is_empty());
    let resize = format!(
        r#"{{"jsonrpc":"2.0","id":7,"method":"pane.resize","params":{{"pane":"{left}","rows":9,"cols":9}}}}"#
    );
    let (resize, resize_bytes) = bus.call(&resize, false, false);
    assert!(resize.contains("Rejected"), "{resize}");
    assert!(resize_bytes.is_empty());
    let (keys, key_bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":8,"method":"pane.send_keys","params":{{"pane":"{left}","keys":"yes"}}}}"#
        ),
        false,
        false,
    );
    assert!(keys.contains("Busy"), "{keys}");
    assert!(key_bytes.is_empty());

    let (answered, answer_bytes) = bus.call(
        r#"{"jsonrpc":"2.0","id":9,"method":"ask.answer","params":{"id":"1","choice":"yes"}}"#,
        false,
        false,
    );
    assert!(answer_bytes.is_empty());
    assert!(answered.contains("Rejected"), "{answered}");
    let (asks, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":10,"method":"ask.list","params":{}}"#,
        false,
        false,
    );
    assert!(asks.contains("\"state\":\"open\""), "{asks}");
    assert!(asks.contains("Ship it?"), "{asks}");
}

#[test]
fn unknown_is_not_idle_and_does_not_type() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    prompt(&mut bus, &pane);
    let _ = bus.start_wait(
        &format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"occupant.start","params":{{"pane":"{pane}","name":"codex","command":"sleep 30","timeout":60000}}}}"#
        ),
        false,
        false,
    );
    let (lied, bytes) = bus.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"occupant.report_state","params":{"name":"codex","state":"blocked"}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(lied.contains("\"state\":\"unknown\""), "{lied}");
    running(&mut bus, &pane, "ls");
    let request = format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"pane.wait_for","params":{{"pane":"{pane}","until":"block","block_id":"1","timeout":60000}}}}"#
    );
    let Wait::Pending(pending) = bus.start_wait(&request, false, false).unwrap().unwrap() else {
        panic!("unknown must not complete the wait");
    };
    assert!(bus.poll_wait(&pending, false, false).is_none());
    let (typed, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":4,"method":"pane.send_keys","params":{{"pane":"{pane}","keys":"y"}}}}"#
        ),
        false,
        false,
    );
    assert!(typed.contains("Busy") || bytes.is_empty(), "{typed}");
    assert!(bytes.is_empty());
    assert!(bus.poll_wait(&pending, false, false).is_none());
}

#[test]
fn events_subscribe_sends_a_snapshot_then_a_resumable_tail() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    prompt(&mut bus, &pane);
    let _ = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"block.run","params":{{"pane":"{pane}","command":"ls"}}}}"#
        ),
        false,
        false,
    );
    let (alias, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"events.subscribe","params":{"filter":"approvals"}}"#,
        false,
        false,
    );
    assert!(alias.contains("Rejected"), "{alias}");

    let (shot, bytes) = bus.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"events.subscribe","params":{"filter":"blocks"}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(shot.contains("ls"), "{shot}");
    assert!(shot.contains("snapshot"), "{shot}");
    let cursor = shot
        .split("\"cursor\":")
        .nth(1)
        .and_then(|rest| rest.split([',', '}']).next())
        .unwrap()
        .to_string();

    bus.feed(&pane, b"\x1b]133;C\x07\x1b]133;D;0\x07");
    bus.call(
        r#"{"jsonrpc":"2.0","id":9,"method":"input.release","params":{}}"#,
        false,
        false,
    );
    prompt(&mut bus, &pane);
    let _ = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":4,"method":"block.run","params":{{"pane":"{pane}","command":"pwd"}}}}"#
        ),
        false,
        false,
    );
    let (tail, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":5,"method":"events.subscribe","params":{{"filter":"blocks","since":{cursor}}}}}"#
        ),
        false,
        false,
    );
    assert!(tail.contains("pwd"), "{tail}");
    assert!(tail.contains("\"events\""), "{tail}");

    let _ = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":6,"method":"ask.open","params":{{"pane":"{pane}","prompt":"Ship it?"}}}}"#
        ),
        false,
        false,
    );
    let (notes, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":7,"method":"events.subscribe","params":{"filter":"notifications"}}"#,
        false,
        false,
    );
    assert!(notes.contains("Ship it?"), "{notes}");
    let (asks, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":8,"method":"events.subscribe","params":{"filter":"asks"}}"#,
        false,
        false,
    );
    assert!(asks.contains("Ship it?"), "{asks}");
}
