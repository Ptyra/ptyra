use ptyra::Session;

#[test]
fn block_run_and_get_use_the_same_submit() {
    let mut session = Session::new();
    session.feed(b"\x1b]133;A\x07");
    let started =
        session.call(r#"{"jsonrpc":"2.0","id":1,"method":"block.run","params":{"command":"ls"}}"#);
    assert!(started.contains("\"command_typed\":\"ls\""), "{started}");
    assert_eq!(session.written(), b"ls\n");

    session.feed(b"\x1b]133;B\x07\x1b]133;C\x07\x1b]133;D;0\x07");
    let fetched =
        session.call(r#"{"jsonrpc":"2.0","id":2,"method":"block.get","params":{"id":"1"}}"#);
    assert!(fetched.contains("\"state\":\"finished\""), "{fetched}");
    assert!(fetched.contains("\"command_typed\":\"ls\""), "{fetched}");
    assert!(fetched.contains("\"exit_code\":0"), "{fetched}");
}

#[test]
fn resize_and_focus_do_not_change_the_pane() {
    let mut session = Session::new();
    let resize =
        session.call(r#"{"jsonrpc":"2.0","id":3,"method":"resize","params":{"cols":3,"rows":3}}"#);
    assert!(resize.contains("Rejected"), "{resize}");
    assert_eq!(session.size(), (24, 80));

    let focus = session.call(r#"{"jsonrpc":"2.0","id":4,"method":"focus","params":{}}"#);
    assert!(focus.contains("Rejected"), "{focus}");
    assert_eq!(session.focus_moves(), 0);
}

#[test]
fn block_run_on_a_dirty_line_does_not_write() {
    let mut session = Session::new();
    session.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
    session.push_pending("echo");
    let response =
        session.call(r#"{"jsonrpc":"2.0","id":5,"method":"block.run","params":{"command":"ls"}}"#);
    assert!(response.contains("Busy"), "{response}");
    assert!(session.written().is_empty());
}
