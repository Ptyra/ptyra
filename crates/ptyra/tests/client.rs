use ptyra::Desk;

#[test]
fn each_client_renders_the_grid_and_scrolls_by_its_own_offset() {
    let mut desk = Desk::new();
    desk.feed(b"one\ntwo\n");
    let first = desk.attach();
    let second = desk.attach();
    assert!(desk.render(first).iter().any(|row| row.contains("one")));
    assert!(desk.render(second).iter().any(|row| row.contains("two")));

    desk.set_scroll(first, 0);
    desk.set_scroll(second, 4);
    assert_eq!(desk.scroll(first), 0);
    assert_eq!(desk.scroll(second), 4);
    assert_eq!(desk.scrollback(first, 0, 4), b"one\n");
    assert_eq!(desk.scroll(second), 4);
}

#[test]
fn selection_stays_local_and_mouse_reports_only_when_asked() {
    let mut desk = Desk::new();
    let client = desk.attach();
    desk.select(client, "hello");
    assert_eq!(desk.selection(client), Some("hello"));
    assert!(desk.written().is_empty());

    desk.report_mouse(client, 1, 1);
    assert!(desk.written().is_empty());

    desk.feed(b"\x1b[?1000h");
    desk.report_mouse(client, 1, 1);
    assert!(!desk.written().is_empty());
    let written = desk.written().len();
    desk.select(client, "other");
    assert_eq!(desk.written().len(), written);
    assert_eq!(desk.selection(client), Some("other"));
}

#[test]
fn copy_on_select_is_off_and_osc52_reaches_only_the_focused_client() {
    let mut desk = Desk::new();
    let focused = desk.attach();
    let other = desk.attach();
    desk.focus(focused);
    desk.select(focused, "secret");
    assert!(!desk.copy_on_select());
    assert_eq!(desk.clipboard(focused), None);
    assert_eq!(desk.clipboard(other), None);

    desk.feed(b"\x1b]52;c;aGVsbG8=\x07");
    assert_eq!(desk.clipboard(focused), Some("hello"));
    assert_eq!(desk.clipboard(other), None);
}

#[test]
fn detach_leaves_the_pane_running_and_reattach_sees_the_current_frame() {
    let mut desk = Desk::new();
    desk.feed(b"\x1b]133;A\x07\x1b]133;B\x07old\n");
    let client = desk.attach();
    desk.detach(client);
    assert!(desk.is_running());
    desk.feed(b"\x1b]133;C\x07\x1b]133;D;0\x07now\n");
    let client = desk.attach();
    assert!(desk.render(client).iter().any(|row| row.contains("now")));
    assert_eq!(desk.blocks().last().unwrap().state, "finished");
    assert!(desk.is_running());
}

#[test]
fn there_is_no_prefix_and_actions_are_named() {
    let mut desk = Desk::new();
    let client = desk.attach();
    desk.key(client, "\u{2}");
    assert_eq!(desk.written(), b"\x02");
    let actions = Desk::actions();
    assert!(actions.contains(&"detach"));
    assert!(actions.contains(&"copy"));
    assert!(actions.iter().all(|action| !action.contains("prefix")));
}

#[test]
fn term_is_a_name_a_remote_host_already_has() {
    assert_eq!(Desk::term(), "xterm-256color");
    let install = Desk::terminfo_install();
    assert!(!install.contains("sh -c"));
    assert!(!install.contains("$SHELL"));
    assert!(!install.contains("ssh"));
    assert_eq!(Desk::remote_command("vim"), "vim");
}
