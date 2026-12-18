use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use ptyra::blocks::Machine;
use ptyra::integrate::ShellHooks;
use ptyra::{derived_text, Desk, KeyResult, Live, Log};

#[test]
fn command_typed_is_submit_or_the_keys_between_b_and_c() {
    let mut machine = Machine::new();
    machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    machine.route_keys("ls");
    machine.feed(b"\x1b]133;C\x07");
    let block = &machine.blocks()[0];
    assert_eq!(block.command_typed.as_deref(), Some("ls"));
    assert_eq!(block.via.as_deref(), Some("client"));
    assert!(!machine.set_command_typed("no"));

    let mut submitted = Machine::new();
    submitted.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    assert!(submitted.set_submitted("echo hi", "api", "api"));
    submitted.route_keys("extra");
    submitted.feed(b"\x1b]133;C\x07");
    let block = &submitted.blocks()[0];
    assert_eq!(block.command_typed.as_deref(), Some("echo hi"));
    assert_eq!(block.via.as_deref(), Some("api"));
    assert_eq!(block.principal.as_deref(), Some("api"));
    assert!(!submitted.set_submitted("later", "api", "api"));
}

#[test]
fn a_reported_command_is_verified_only_with_the_nonce() {
    let mut machine = Machine::new();
    machine.set_nonce("n1");
    machine.feed(b"\x1b]133;A\x07");
    machine.feed(b"\x1b]633;E;ls;n1\x07");
    let block = &machine.blocks()[0];
    assert_eq!(block.command_reported.as_deref(), Some("ls"));
    assert!(block.report_verified);

    machine.feed(b"\x1b]633;E;pwd\x07");
    let block = &machine.blocks()[0];
    assert_eq!(block.command_reported.as_deref(), Some("pwd"));
    assert!(!block.report_verified);
}

#[test]
fn fullscreen_is_not_decoded_and_agent_text_is_only_what_the_client_records() {
    let mut machine = Machine::new();
    machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;C\x07");
    machine.feed(b"running");
    machine.note_fullscreen();
    let block = &machine.blocks()[0];
    assert!(block.fullscreen);
    assert!(block.snapshot_ref.is_none());
    assert!(derived_text(b"running", 80, block.fullscreen).is_none());

    let mut raw = Machine::new();
    raw.feed(b"\x1b[?1049hagent transcript\x1b[?1049l");
    assert!(raw.blocks().is_empty());
    let id = raw.record_agent("the transcript", "codex");
    assert_eq!(raw.blocks().len(), 1);
    assert_eq!(raw.blocks()[0].id, id);
    assert_eq!(
        raw.blocks()[0].agent_text.as_deref(),
        Some("the transcript")
    );
}

#[test]
fn bytes_after_finish_stay_in_the_pane_log_and_out_of_the_block() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;C\x07");
    live.feed(b"hello");
    live.feed(b"\x1b]133;D;0\x07");
    live.feed(b"after");
    let (got, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"block.get","params":{"id":"1"}}"#,
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(got.contains("hello"), "{got}");
    assert!(!got.contains("after"), "{got}");
}

#[test]
fn no_integration_does_not_invent_a_block() {
    let mut live = Live::new();
    live.set_integration(false);
    let (missing, bytes) = live.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"block.run","params":{"command":"ls"}}"#,
        false,
        false,
    );
    assert!(missing.contains("NoIntegration"), "{missing}");
    assert!(bytes.is_empty());

    let (explicit, _) = live.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"block.run","params":{"command":"ls","wait_for":true}}"#,
        false,
        false,
    );
    assert!(!explicit.contains("NoIntegration"), "{explicit}");
    let (listed, _) = live.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"block.list","params":{}}"#,
        false,
        false,
    );
    assert!(listed.contains("\"result\":[]"), "{listed}");
}

#[test]
fn a_replayed_key_writes_nothing_and_survives_a_restart() {
    let mut live = Live::new();
    live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    let request = r#"{"jsonrpc":"2.0","id":1,"method":"block.run","params":{"command":"echo hi","idempotency_key":"k1"}}"#;
    let (first, bytes) = live.call(request, false, false);
    assert_eq!(bytes, b"echo hi\n");
    assert!(first.contains("\"via\":\"api\""), "{first}");
    let (second, bytes) = live.call(request, false, false);
    assert!(bytes.is_empty());
    assert!(second.contains("\"command_typed\":\"echo hi\""), "{second}");
    assert!(second.contains("\"id\":\"1\""), "{second}");

    let dir = temp::dir().join(format!(
        "ptyra-key-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut log = Log::create(&dir, 1024);
    assert!(matches!(log.submit_keyed("k1", "ls"), KeyResult::Wrote(_)));
    drop(log);
    let mut log = Log::open(&dir);
    assert!(matches!(log.submit_keyed("k1", "ls"), KeyResult::Replay(_)));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_remote_shell_is_not_wrapped() {
    assert!(ShellHooks::installs_hooks("/bin/zsh"));
    assert!(!ShellHooks::installs_hooks("ssh"));
    assert!(!ShellHooks::installs_hooks("/usr/bin/ssh"));
    let hint = ShellHooks::remote_oneliner();
    assert!(hint.contains("133"));
    assert!(!hint.contains("ssh"));
    assert_eq!(Desk::remote_command("ssh host"), "ssh host");
}

#[path = "support/temp.rs"]
mod temp;
