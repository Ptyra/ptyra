use ptyra::{Busy, Session};

#[test]
fn prompt_inserts_a_row_and_submit_records_what_it_wrote() {
    let mut session = Session::new();
    session.feed(b"\x1b]133;A\x07");
    let block = &session.blocks()[0];
    assert_eq!(block.state, "prompt");
    assert_eq!(block.command_typed, None);

    session.submit("ls").unwrap();
    assert_eq!(session.written(), b"ls\n");
    assert_eq!(session.blocks()[0].command_typed.as_deref(), Some("ls"));

    session.feed(b"\x1b]133;B\x07\x1b]133;C\x07\x1b]133;D;0\x07");
    let block = &session.blocks()[0];
    assert_eq!(block.state, "finished");
    assert_eq!(block.exit_code, Some(0));
    assert_eq!(block.command_typed.as_deref(), Some("ls"));
}

#[test]
fn dirty_line_is_busy_and_writes_nothing() {
    let mut session = Session::new();
    session.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    session.push_pending("echo");
    assert_eq!(session.submit("ls"), Err(Busy));
    assert!(session.written().is_empty());
    assert_eq!(session.blocks()[0].command_typed, None);
}

#[test]
fn open_ask_is_busy_and_writes_nothing() {
    let mut session = Session::new();
    session.feed(b"\x1b]133;A\x07");
    session.open_ask();
    assert_eq!(session.submit("ls"), Err(Busy));
    assert!(session.written().is_empty());
    assert_eq!(session.blocks()[0].command_typed, None);
}
