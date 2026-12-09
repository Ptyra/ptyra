use ptyra::Session;

#[test]
fn occupant_name_is_unique_and_clears_when_the_process_exits() {
    let mut session = Session::new();
    assert!(session.start_occupant("Codex", "true").is_err());
    assert!(session.start_occupant("1codex", "true").is_err());
    assert!(session.start_occupant("", "true").is_err());
    assert!(session.start_occupant(&"a".repeat(33), "true").is_err());
    session.start_occupant(&"a".repeat(32), "true").unwrap();
    wait_until_gone(&mut session, &"a".repeat(32));

    session.start_occupant("codex", "sleep 30").unwrap();
    assert_eq!(session.occupant("codex").unwrap().state, "unknown");
    assert!(session.start_occupant("codex", "sleep 30").is_err());
    session.wait_exit("codex");
    assert!(session.occupant("codex").is_none());

    session.start_occupant("a_b-1", "true").unwrap();
    wait_until_gone(&mut session, "a_b-1");
}

fn wait_until_gone(session: &mut Session, name: &str) {
    for _ in 0..50 {
        session.reap();
        if session.occupant(name).is_none() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{name} was still live");
}

#[test]
fn blocked_is_an_open_ask_and_other_reports_stay_unknown() {
    let mut session = Session::new();
    session.start_occupant("codex", "sleep 30").unwrap();
    session.report_state("codex", "working").unwrap();
    assert_eq!(session.occupant("codex").unwrap().state, "working");
    session.report_state("codex", "idle").unwrap();
    assert_eq!(session.occupant("codex").unwrap().state, "idle");
    session.report_state("codex", "done").unwrap();
    assert_eq!(session.occupant("codex").unwrap().state, "done");

    session.report_state("codex", "blocked").unwrap();
    assert_eq!(session.occupant("codex").unwrap().state, "unknown");

    session.report_state("codex", "idle").unwrap();
    session.open_ask_for("codex");
    assert_eq!(session.occupant("codex").unwrap().state, "blocked");
    session.report_state("codex", "idle").unwrap();
    assert_eq!(session.occupant("codex").unwrap().state, "blocked");
    session.wait_exit("codex");
}

#[test]
fn wait_completes_on_finish_or_ack_and_timeout_leaves_it_running() {
    let mut session = Session::new();
    session.feed(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;C\x07");
    let id = session.blocks()[0].id.clone();
    session.arm_wait(&id);
    session.show_on_screen("ls\nfinished");
    session.start_occupant("codex", "sleep 30").unwrap();
    session.report_state("codex", "idle").unwrap();
    session.report_state("codex", "done").unwrap();
    assert_eq!(session.wait_state(&id), "pending");

    session.ack_block(&id);
    assert_eq!(session.wait_state(&id), "done");
    assert_eq!(session.blocks()[0].state, "running");
    session.wait_exit("codex");

    let mut session = Session::new();
    session.feed(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;C\x07");
    let id = session.blocks()[0].id.clone();
    session.arm_wait(&id);
    session.show_on_screen("done");
    assert_eq!(session.wait_state(&id), "pending");
    session.feed(b"\x1b]133;D;0\x07");
    assert_eq!(session.wait_state(&id), "done");
    assert_eq!(session.blocks()[0].state, "finished");

    let mut session = Session::new();
    session.feed(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;C\x07");
    let id = session.blocks()[0].id.clone();
    session.arm_wait(&id);
    session.timeout_wait(&id);
    assert_eq!(session.wait_state(&id), "timeout");
    assert_eq!(session.blocks()[0].state, "running");
}

#[test]
fn grid_input_does_not_answer_an_ask_and_send_keys_writes_nothing() {
    let mut session = Session::new();
    session.feed(b"\x1b]133;A\x07");
    session.open_ask();
    session.click_grid();
    session.key_to_grid("y");
    assert!(session.ask_is_open());
    assert_eq!(session.answer_of(), None);
    assert_eq!(session.send_keys("y"), Err(ptyra::Busy));
    assert!(session.written().is_empty());
}

#[test]
fn an_unfocused_client_can_answer_without_typing() {
    let mut session = Session::new();
    session.start_occupant("codex", "sleep 30").unwrap();
    session.report_state("codex", "working").unwrap();
    session.open_ask_for("codex");
    session.focus_client();
    let moves = session.focus_moves();
    session.answer("yes", "other").unwrap();
    assert_eq!(session.focus_moves(), moves);
    assert_eq!(session.answer_of(), Some("yes"));
    assert!(!session.ask_is_open());
    assert!(session.written().is_empty());
    assert_eq!(session.occupant("codex").unwrap().state, "working");
    session.wait_exit("codex");
}

#[test]
fn splits_and_occupant_starts_do_not_move_the_keyboard() {
    let mut session = Session::new();
    session.watch("alice");
    session.watch("bob");
    session.focus_client();
    let moves = session.focus_moves();
    session.split();
    session.start_occupant("codex", "sleep 30").unwrap();
    assert_eq!(session.focus_moves(), moves);

    session.note_failure();
    assert_eq!(session.badge("alice"), (false, true));
    assert_eq!(session.badge("bob"), (false, true));
    session.look("alice");
    assert_eq!(session.badge("alice"), (true, false));
    assert_eq!(session.badge("bob"), (false, true));
    session.wait_exit("codex");
}
