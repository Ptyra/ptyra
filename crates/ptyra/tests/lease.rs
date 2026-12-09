use ptyra::{Gate, Kind};

fn desktop() -> Gate {
    let mut gate = Gate::new(24, 80);
    gate.attach("desktop", Kind::Native, 40, 10);
    gate.focus_native("desktop").unwrap();
    gate.attach("api", Kind::Control, 20, 5);
    gate
}

#[test]
fn one_lease_and_the_size_owner_writes_only_when_it_is_free() {
    let mut gate = desktop();
    assert!(gate.input("phone", "x").is_err());
    assert_eq!(gate.input("desktop", "a").unwrap(), b"a");

    gate.attach("phone", Kind::Native, 10, 20);
    assert_eq!(gate.size(), (24, 80));
    assert_eq!(gate.size_owner(), Some("desktop"));
    assert!(gate.resize("phone", 10, 20).is_err());
    assert_eq!(gate.size(), (24, 80));
    assert!(gate.resize("api", 30, 100).is_err());
    assert_eq!(gate.size(), (24, 80));

    gate.acquire("api").unwrap();
    assert!(gate.input("desktop", "b").is_err());
    assert_eq!(gate.input("api", "c").unwrap(), b"c");
    gate.release("api").unwrap();
    assert_eq!(gate.input("desktop", "d").unwrap(), b"d");
}

#[test]
fn submit_takes_the_lease_and_rejects_a_line_that_is_too_long() {
    let mut gate = desktop().line_limit(3);
    assert!(gate.submit("api", "abcd").is_err());
    assert!(gate.lease().is_none());
    assert_eq!(gate.submit("api", "ls").unwrap(), b"ls\n");
    assert_eq!(gate.lease(), Some("api"));
    assert!(gate.acquire("desktop").is_err());
    gate.release("api").unwrap();
    assert!(gate.lease().is_none());
}

#[test]
fn focus_moves_only_that_client_and_a_mismatch_does_not_restart() {
    let mut gate = desktop();
    gate.attach("other", Kind::Native, 24, 80);
    gate.focus("other", "pane").unwrap();
    assert_eq!(gate.keyboard("other"), Some("pane"));
    assert!(gate.keyboard("desktop").is_none());
    assert!(gate.focus("other", "pane").is_err());
    assert_eq!(gate.keyboard("other"), Some("pane"));
    assert!(gate.focus("other", "missing").is_err());
    assert_eq!(gate.keyboard("other"), Some("pane"));

    let enabled = gate.hello("api", 1, &["input", "explode"]).unwrap();
    assert_eq!(enabled, vec!["input".to_string()]);
    assert!(gate.hello("api", 2, &["input"]).is_err());
    assert!(gate.enabled("api").is_empty());
    assert!(!gate.restarted());
    assert!(gate.running());
    assert!(gate.other_panes_running());
}

#[test]
fn paste_is_one_buffer_keys_are_not_a_prefix_and_disconnect_keeps_the_pane() {
    let mut gate = desktop();
    gate.set_bracketed(true);
    gate.acquire("api").unwrap();
    assert_eq!(
        gate.paste("api", "a\nb").unwrap(),
        b"\x1b[200~a\nb\x1b[201~"
    );
    gate.release("api").unwrap();
    assert_eq!(gate.key("desktop", "\u{2}").unwrap(), "\u{2}".as_bytes());
    assert_eq!(gate.key("desktop", "\u{1b}").unwrap(), b"\x1b");
    assert_eq!(gate.key("desktop", "A").unwrap(), b"A");

    gate.acquire("desktop").unwrap();
    let size = gate.size();
    gate.disconnect("desktop");
    assert!(gate.lease().is_none());
    assert!(gate.size_owner().is_none());
    assert_eq!(gate.size(), size);
    assert!(gate.running());
}
