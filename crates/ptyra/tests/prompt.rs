use ptyra::{Desk, Notice, Workspace};

fn prompt() -> (Desk, u64) {
    let mut desk = Desk::new();
    let client = desk.attach();
    desk.focus(client);
    desk.feed(b"\x1b]133;A\x07");
    (desk, client)
}

#[test]
fn the_editor_is_only_on_at_a_prompt_without_mouse_or_alt_screen() {
    let mut desk = Desk::new();
    let client = desk.attach();
    assert!(!desk.editor_open());
    desk.key(client, "ls");
    assert_eq!(desk.written(), b"ls");
    assert_eq!(desk.pending_input(), "");

    desk.feed(b"\x1b]133;A\x07");
    assert!(desk.editor_open());
    desk.feed(b"\x1b]133;B\x07");
    assert!(desk.editor_open());
    desk.feed(b"\x1b]133;C\x07");
    assert!(!desk.editor_open());
    desk.key(client, "x");
    assert!(desk.written().ends_with(b"x"));

    desk.feed(b"\x1b]133;D;0\x07\x1b]133;A\x07");
    assert!(desk.editor_open());
    desk.feed(b"\x1b[?1049h");
    assert!(!desk.editor_open());
    desk.key(client, "q");
    assert!(desk.written().ends_with(b"q"));
    desk.feed(b"\x1b[?1049l");
    assert!(desk.editor_open());
    desk.feed(b"\x1b[?1000h");
    assert!(!desk.editor_open());
    desk.key(client, "r");
    assert!(desk.written().ends_with(b"r"));
}

#[test]
fn tab_history_and_vi_mode_reach_the_shell() {
    let (mut desk, client) = prompt();
    desk.key(client, "e");
    desk.key(client, "\t");
    desk.key(client, "\x1b[A");
    desk.key(client, "\x1b");
    assert_eq!(desk.pending_input(), "e");
    assert_eq!(desk.written(), b"\t\x1b[A\x1b");
}

#[test]
fn selecting_a_block_keeps_the_keyboard_and_rerun_uses_the_typed_command() {
    let (mut desk, client) = prompt();
    desk.feed(b"\x1b]7;file://host/home/proj\x07");
    desk.key(client, "ls");
    assert_eq!(desk.pending_input(), "ls");
    desk.submit();
    desk.feed(b"\x1b]133;B\x07\x1b]133;C\x07\x1b]133;D;1\x07\x1b]133;A\x07");
    let id = desk.blocks()[0].id.clone();
    assert_eq!(desk.blocks()[0].command_typed.as_deref(), Some("ls"));
    assert_eq!(desk.blocks()[0].cwd.as_deref(), Some("/home/proj"));

    desk.select_block(&id);
    assert_eq!(desk.selected_block(), Some(id.as_str()));
    assert_eq!(desk.focused(), Some(client));
    let again = desk.rerun(&id).unwrap();
    assert_eq!(again.command, "ls");
    assert_eq!(again.cwd.as_deref(), Some("/home/proj"));
    assert_eq!(desk.focused(), Some(client));
    assert!(desk.written().ends_with(b"ls\n"));
}

#[test]
fn the_workspace_tree_marks_failure_from_the_exit_code() {
    let mut workspace = Workspace::new();
    workspace.watch("alice");
    workspace.watch("bob");
    workspace.add_pane("left");
    workspace.add_pane("right");
    workspace.add_occupant("left", "codex");
    workspace.finish("left", 1);
    workspace.finish("right", 0);
    workspace.output_line();

    let tree = workspace.tree();
    assert_eq!(tree[0].id, "left");
    assert_eq!(tree[0].occupants, vec!["codex".to_string()]);
    assert_eq!(tree[0].exit_code, Some(1));
    assert!(tree[0].failed);
    assert_eq!(tree[1].exit_code, Some(0));
    assert!(!tree[1].failed);

    assert_eq!(workspace.notices("alice"), &[Notice::BlockFailed]);
    workspace.open_ask();
    workspace.occupant_done("codex");
    assert_eq!(
        workspace.notices("alice"),
        &[Notice::BlockFailed, Notice::AskOpened, Notice::OccupantDone]
    );
    workspace.look("alice");
    assert_eq!(
        workspace.notices("alice"),
        &[Notice::BlockFailed, Notice::AskOpened]
    );
    assert!(workspace.notices("bob").contains(&Notice::OccupantDone));
}
