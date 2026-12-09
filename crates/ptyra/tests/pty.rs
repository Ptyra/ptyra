use std::thread;
use std::time::Duration;

use ptyra::frame::{decode_all, Buffer, ServerFrame};
use ptyra::PtyPane;

// A stalled reader means the child never exits. This is the ceiling for "never",
// sized for a heavily loaded machine. A healthy run returns as soon as the child exits.
const EXIT_BUDGET: Duration = Duration::from_secs(30);

#[test]
fn reader_does_not_stall_the_child_when_the_client_is_not_reading() {
    // 200KB is larger than a PTY buffer. If the reader blocks on the client,
    // this child never exits.
    let mut pane = PtyPane::spawn(
        8,
        40,
        "dd if=/dev/zero bs=200000 count=1 2>/dev/null | tr '\\0' x; printf '\\nDONE\\n'",
    );
    let status = pane.wait_timeout(EXIT_BUDGET);
    assert!(
        status.is_some_and(|status| status.success()),
        "child did not exit"
    );
    assert!(
        pane.screen_text().contains("DONE"),
        "{}",
        pane.screen_text()
    );
}

#[test]
fn typed_bytes_show_up_on_the_screen() {
    let mut pane = PtyPane::spawn(8, 40, "cat");
    pane.write_all(b"hello\n");
    let mut saw = false;
    for _ in 0..50 {
        if pane.screen_text().contains("hello") {
            saw = true;
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(saw, "{}", pane.screen_text());
    pane.write_all(&[0x04]);
    let _ = pane.wait_timeout(Duration::from_secs(2));
}

#[test]
fn lagged_client_receives_one_snapshot_of_the_final_screen() {
    let mut pane = PtyPane::spawn(
        8,
        40,
        "dd if=/dev/zero bs=200000 count=1 2>/dev/null | tr '\\0' x; printf '\\nDONE\\n'",
    );
    let status = pane.wait_timeout(EXIT_BUDGET);
    assert!(status.is_some_and(|status| status.success()));
    let frame = pane.next_frame().expect("a frame");
    let decoded = decode_all(&frame).expect("frame bytes");
    assert_eq!(
        decoded.len(),
        1,
        "a lagged client gets one frame, not a backlog"
    );
    match &decoded[0] {
        ServerFrame::Snapshot(snapshot) => {
            assert_eq!(snapshot.buffer, Buffer::Primary);
            let text: String = snapshot
                .rows
                .iter()
                .flatten()
                .map(|cell| cell.text.as_str())
                .collect();
            assert!(text.contains("DONE"), "{text}");
        }
        other => panic!("expected a snapshot, got {other:?}"),
    }
    assert!(pane.next_frame().is_none());
}
