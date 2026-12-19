use ptyra::{AskRow, Desk, Notice, Workspace};

fn prompt() -> (Desk, u64) {
    let mut desk = Desk::new();
    let client = desk.attach();
    desk.focus(client);
    desk.feed(b"\x1b]133;A\x07");
    (desk, client)
}

#[test]
fn the_tree_shows_panes_and_labels_unknown_as_unknown() {
    let mut workspace = Workspace::new();
    workspace.add_pane("p3");
    workspace.add_occupant("p3", "codex");
    let tree = workspace.tree();
    assert_eq!(tree[0].workspace, "w1");
    assert_eq!(tree[0].id, "p3");
    assert_eq!(tree[0].occupants, vec!["codex".to_string()]);
    assert_eq!(tree[0].states, vec!["unknown".to_string()]);
    assert_ne!(tree[0].states[0], "idle");

    workspace.report_state("p3", "codex", "blocked");
    assert_eq!(workspace.tree()[0].states, vec!["unknown".to_string()]);
    workspace.report_state("p3", "codex", "working");
    assert_eq!(workspace.tree()[0].states, vec!["working".to_string()]);
    workspace.report_state("p3", "codex", "idle");
    assert_eq!(workspace.tree()[0].states, vec!["idle".to_string()]);
}

#[test]
fn new_tab_rename_resize_and_copy_are_on_screen_actions() {
    let (mut desk, client) = prompt();
    let other = desk.attach();
    assert!(Desk::actions().contains(&"new_tab"));
    assert!(Desk::actions().contains(&"rename"));
    assert!(Desk::actions().contains(&"resize"));
    assert!(Desk::actions().contains(&"copy"));
    assert!(Desk::keymap().is_empty());
    assert!(!Desk::needs_config());

    let written = desk.written().len();
    let tabs = desk.tabs().len();
    assert!(desk.perform(client, "new_tab"));
    desk.rename(client, "notes");
    assert!(desk.resize(client, 40, 120));
    assert!(!desk.resize(other, 10, 20));
    desk.select(client, "hi");
    assert!(desk.perform(client, "copy"));
    assert_eq!(desk.written().len(), written);
    assert_eq!(desk.tabs().len(), tabs + 1);
    assert_eq!(desk.title(), "notes");
    assert_eq!(desk.size(), (40, 120));
    assert_eq!(desk.clipboard(client), Some("hi"));
    assert_eq!(desk.focused(), Some(client));

    desk.key(client, "\u{2}");
    assert_eq!(desk.tabs().len(), tabs + 1);
    assert!(desk.written().ends_with(b"\x02"));
}

#[test]
fn history_sits_beside_the_grid_and_a_running_command_is_only_a_row() {
    let mut desk = Desk::new();
    let client = desk.attach();
    desk.focus(client);
    desk.set_now(0);
    desk.feed(b"\x1b]133;A\x07");
    desk.feed(b"\x1b]7;file://host/tmp/work\x07");
    desk.key(client, "ls");
    desk.submit();
    desk.feed(b"\x1b]133;B\x07\x1b]133;C\x07");
    desk.set_now(25);
    desk.feed(b"\x1b]133;D;1\x07\x1b]133;A\x07");
    desk.key(client, "sleep");
    desk.submit();
    desk.feed(b"\x1b]133;B\x07\x1b]133;C\x07");
    desk.set_now(80);

    let rows = desk.history();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].command, "ls");
    assert_eq!(rows[0].cwd.as_deref(), Some("/tmp/work"));
    assert_eq!(rows[0].exit_code, Some(1));
    assert_eq!(rows[0].duration_ms, Some(25));
    assert_eq!(rows[0].via.as_deref(), Some("client"));
    assert_eq!(rows[0].principal.as_deref(), Some("native"));
    assert!(rows[0].failed);
    assert_eq!(rows[1].command, "sleep");
    assert_eq!(rows[1].exit_code, None);
    assert_eq!(rows[1].duration_ms, Some(55));
    assert!(!rows[1].failed);

    desk.set_scroll(client, 5);
    desk.key(client, "a");
    assert_eq!(desk.scroll(client), 5);
    let raw = desk.scrollback(client, 0, u64::MAX);
    let raw = String::from_utf8_lossy(&raw);
    assert!(!raw.contains("principal"));
    assert!(!desk.render(client).join("\n").contains("via"));
}

#[test]
fn clicking_a_block_selects_it_and_leaves_the_prompt_the_keyboard() {
    let (mut desk, client) = prompt();
    desk.feed(b"\x1b]7;file://host/home/proj\x07");
    desk.key(client, "ls");
    desk.submit();
    desk.feed(b"\x1b]133;B\x07\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07");
    let id = desk.blocks()[0].id.clone();
    let other = desk.attach();
    let size = desk.size();

    desk.click_block(other, &id);
    assert_eq!(desk.selected_block(), Some(id.as_str()));
    assert_eq!(desk.focused(), Some(client));
    assert_eq!(desk.size(), size);

    let again = desk.rerun(&id).unwrap();
    assert_eq!(again.command, "ls");
    assert_eq!(again.cwd.as_deref(), Some("/home/proj"));
    desk.feed(b"\x1b]133;B\x07\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07");
    desk.paste(client, "pwd");
    assert_eq!(desk.pending_input(), "pwd");
    assert!(!desk.written().ends_with(b"pwd"));
    desk.key(client, "\x1b[A");
    desk.key(client, "\x1b[1;5A");
    assert_eq!(desk.selected_block(), Some(id.as_str()));
    assert!(desk.written().windows(3).any(|bytes| bytes == b"\x1b[A"));
    assert!(desk.pending_input().starts_with("pwd"));
}

#[test]
fn asks_stay_up_without_focus_and_a_new_client_sees_them() {
    let mut workspace = Workspace::new();
    workspace.watch("alice");
    workspace.add_pane("p3");
    workspace.add_occupant("p3", "codex");
    let id = workspace.open_ask_for("p3", "codex", "ship?");
    let mut desk = Desk::new();
    let client = desk.attach();
    desk.feed(b"\x1b[?1000h");
    assert!(!desk.accepts_input());

    let listed = workspace.asks();
    assert_eq!(
        listed,
        vec![AskRow {
            id: id.clone(),
            pane: "p3".to_string(),
            occupant: "codex".to_string(),
            prompt: "ship?".to_string(),
        }]
    );
    let tree = workspace.tree();
    assert_eq!(tree[0].states, vec!["blocked".to_string()]);
    assert_eq!(tree[0].prompts, vec![Some("ship?".to_string())]);

    desk.set_scroll(client, 9);
    workspace.note_scroll();
    assert_eq!(workspace.asks().len(), 1);
    desk.detach(client);
    workspace.watch("carol");
    let again = desk.attach();
    assert!(desk.render(again).is_empty() || desk.is_running());
    assert_eq!(workspace.asks(), listed);

    assert!(workspace.cancel(&id));
    assert!(workspace.asks().is_empty());
    workspace.report_state("p3", "codex", "working");
    let id = workspace.open_ask_for("p3", "codex", "again?");
    assert!(workspace.answer(&id));
    assert!(workspace.asks().is_empty());
    assert_eq!(workspace.tree()[0].states, vec!["working".to_string()]);
    assert_eq!(workspace.tree()[0].prompts, vec![None]);
}

#[test]
fn the_editor_shows_shell_completions_or_nothing() {
    let (mut desk, client) = prompt();
    assert!(desk.completions().is_none());
    desk.key(client, "l");
    desk.key(client, "\t");
    desk.key(client, "\x12");
    desk.key(client, "\x1b[Z");
    assert_eq!(desk.pending_input(), "l");
    assert_eq!(desk.written(), b"\t\x12\x1b[Z");
    assert!(desk.completions().is_none());
    desk.offer_completions(vec!["ls".to_string(), "less".to_string()]);
    assert_eq!(
        desk.completions().unwrap(),
        &["ls".to_string(), "less".to_string()]
    );
}

#[test]
fn search_uses_primary_scrollback_and_the_block_index() {
    let (mut desk, client) = prompt();
    let other = desk.attach();
    desk.feed(b"find-me\r\n");
    desk.feed(b"\x1b[?1049h");
    desk.feed(b"only-alt\r\n");
    desk.feed(b"\x1b[?1049l");
    desk.feed(b"\x1b]999;raw-only\x07");
    desk.key(client, "make");
    desk.submit();
    desk.feed(b"\x1b]133;B\x07\x1b]133;C\x07\x1b]133;D;0\x07");

    desk.set_scroll(other, 7);
    let hits = desk.search(client, "find-me");
    assert!(hits.iter().any(|hit| hit.source == "scrollback"));
    assert!(desk.search(client, "only-alt").is_empty());
    assert!(desk.search(client, "raw-only").is_empty());
    assert!(desk
        .search(client, "make")
        .iter()
        .any(|hit| hit.source == "block"));
    assert_eq!(desk.scroll(other), 7);
    assert!(desk
        .search(other, "find-me")
        .iter()
        .any(|hit| hit.source == "scrollback"));
}

#[test]
fn a_notice_does_not_focus_a_pane_or_eat_the_next_key() {
    let (mut desk, client) = prompt();
    desk.notify(client, Notice::AskOpened);
    desk.notify(client, Notice::BlockFailed);
    assert_eq!(desk.focused(), Some(client));
    desk.key(client, "q");
    assert_eq!(desk.pending_input(), "q");
    assert_eq!(
        desk.notices(client),
        &[Notice::AskOpened, Notice::BlockFailed]
    );
    desk.feed(b"hello\n");
    assert_eq!(desk.notices(client).len(), 2);

    let mut workspace = Workspace::new();
    workspace.watch("alice");
    workspace.watch("bob");
    workspace.add_pane("p3");
    workspace.add_occupant("p3", "codex");
    workspace.occupant_done("codex");
    assert!(workspace.notices("alice").contains(&Notice::OccupantDone));
    workspace.look("alice");
    assert!(!workspace.notices("alice").contains(&Notice::OccupantDone));
    assert!(workspace.notices("bob").contains(&Notice::OccupantDone));
    workspace.output_line();
    assert_eq!(workspace.notices("bob").len(), 1);
}

#[test]
fn copy_is_explicit_and_a_block_copy_survives_a_redraw() {
    let (mut desk, client) = prompt();
    assert!(!desk.copy_mode());
    desk.select(client, "hello");
    desk.release_mouse(client);
    assert_eq!(desk.clipboard(client), None);

    desk.copy(client);
    assert_eq!(desk.clipboard(client), Some("hello"));
    desk.clear_selection(client);
    desk.copy(client);
    assert_eq!(desk.clipboard(client), Some("hello"));

    desk.key(client, "ls");
    desk.submit();
    desk.feed(b"\x1b]133;B\x07listing\n\x1b]133;C\x07\x1b]133;D;0\x07");
    let id = desk.blocks()[0].id.clone();
    desk.copy_block(client, &id);
    let copied = desk.clipboard(client).unwrap().to_string();
    assert!(copied.contains("listing"));
    desk.feed(b"gone\r\n");
    assert_eq!(desk.clipboard(client).unwrap(), copied);

    desk.focus(client);
    let other = desk.attach();
    desk.feed(b"\x1b]52;c;aGVsbG8=\x07");
    assert_eq!(desk.clipboard(client), Some("hello"));
    assert_eq!(desk.clipboard(other), None);
}

#[test]
fn term_is_xterm_256color_and_terminfo_does_not_wrap_a_remote_shell() {
    assert_eq!(Desk::term(), "xterm-256color");
    assert!(!Desk::term().contains("ptyra"));
    let install = Desk::terminfo_install();
    assert!(install.contains("tic"));
    assert!(!install.contains("ssh"));
    assert!(!install.contains("sh -c"));
    assert_eq!(Desk::remote_command("vim"), "vim");
}
