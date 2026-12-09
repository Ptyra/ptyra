use ptyra::blocks::Machine;

#[test]
fn plain_bytes_do_not_invent_a_block() {
    let mut machine = Machine::new();
    machine.feed(b"hello\r\n");
    assert!(machine.blocks().is_empty());
}

#[test]
fn empty_enter_finishes_without_a_command_body() {
    let mut machine = Machine::new();
    machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;D\x07");
    let blocks = machine.blocks();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].state, "finished");
    assert_eq!(blocks[0].exit_code, None);
    assert!(blocks[0].parent_id.is_none());
}

#[test]
fn d_without_c_finishes_from_input() {
    let mut machine = Machine::new();
    machine.feed(b"\x1b]133;A\x1b\\\x1b]133;B\x1b\\\x1b]133;D;0\x1b\\");
    let block = &machine.blocks()[0];
    assert_eq!(block.state, "finished");
    assert_eq!(block.exit_code, Some(0));
}

#[test]
fn prompt_redraw_does_not_mint_a_child() {
    let mut machine = Machine::new();
    machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;A\x07");
    assert_eq!(machine.blocks().len(), 1);
    assert_eq!(machine.blocks()[0].state, "input");
}

#[test]
fn host_change_while_running_opens_a_child_block() {
    let mut machine = Machine::new();
    machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;C\x07");
    machine.feed(b"\x1b]7;file://remote/home\x07");
    machine.feed(b"\x1b]133;A\x07");
    let blocks = machine.blocks();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[1].parent_id.as_deref(), Some(blocks[0].id.as_str()));
    assert_eq!(blocks[1].state, "prompt");
    assert_eq!(blocks[0].state, "running");
}

#[test]
fn vscode_633_is_the_same_machine() {
    let mut machine = Machine::new();
    machine.feed(b"\x1b]633;A\x07\x1b]633;B\x07\x1b]633;C\x07\x1b]633;D;2\x07");
    let block = &machine.blocks()[0];
    assert_eq!(block.state, "finished");
    assert_eq!(block.exit_code, Some(2));
}

/// A program's ST-terminated OSC right before the shell's BEL markers must not
/// swallow them. OSC 9;4 progress is the common case (M33).
#[test]
fn an_st_terminated_osc_does_not_swallow_the_next_marker() {
    let mut machine = Machine::new();
    machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;C\x07");
    machine.feed(b"\x1b]9;4;1;42\x1b\\\x1b]133;D;0\x07\x1b]133;A\x07");
    let block = &machine.blocks()[0];
    assert_eq!(block.state, "finished");
    assert_eq!(block.exit_code, Some(0));
}
