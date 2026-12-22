use std::os::unix::fs::MetadataExt;

use ptyra::frame::{dump, Buffer, WireCell};
use ptyra::{bind_user_socket, Fault, Grid};

fn hello(proto: u32, token: Option<&str>, caps: &[&str]) -> String {
    serde_json::json!({
        "proto": proto,
        "principal": "native",
        "token": token,
        "caps": caps,
        "extra": 1,
    })
    .to_string()
}

#[test]
fn handshake_is_hello_then_welcome_and_a_mismatch_does_not_restart() {
    let mut grid = Grid::open("p1");
    let welcome = grid.hello(&hello(1, None, &[]), Some(10)).unwrap();
    assert_eq!(welcome.proto, 1);
    assert!(!welcome.connection_id.is_empty());
    let dumped = serde_json::to_value(&welcome).unwrap();
    assert!(dumped.get("workspace").is_none());
    assert!(dumped.get("workspaces").is_none());
    assert!(grid.connection_open(&welcome.connection_id));

    let err = grid.hello(&hello(2, None, &[]), Some(10)).unwrap_err();
    assert_eq!(err, Fault::ProtocolMismatch);
    assert!(grid.connection_open(&welcome.connection_id));
}

#[test]
fn a_direct_connection_records_the_uid_and_a_forward_needs_a_token() {
    let mut grid = Grid::open("p1");
    let welcome = grid.hello(&hello(1, None, &[]), Some(42)).unwrap();
    assert_eq!(grid.peer_uid(&welcome.connection_id), Some(42));

    let missing = grid.hello(&hello(1, None, &[]), None).unwrap_err();
    assert_eq!(missing, Fault::Rejected);
    let forwarded = grid.hello(&hello(1, Some("secret"), &[]), None).unwrap();
    assert_eq!(grid.peer_uid(&forwarded.connection_id), None);
    let dumped = serde_json::to_value(&forwarded).unwrap();
    assert!(dumped.get("workspaces").is_none());
}

#[test]
fn caps_gate_images_and_kitty_only() {
    let mut grid = Grid::open("p1");
    let left = grid
        .hello(
            &hello(1, None, &["images", "truecolor", "explode"]),
            Some(1),
        )
        .unwrap();
    let right = grid.hello(&hello(1, None, &["kitty"]), Some(2)).unwrap();
    assert_eq!(left.caps_accepted, vec!["images".to_string()]);
    assert_eq!(right.caps_accepted, vec!["kitty".to_string()]);
    assert!(grid.accepts_image(&left.connection_id));
    assert!(!grid.accepts_image(&right.connection_id));
    assert!(!grid.kitty(&left.connection_id));
    assert!(grid.kitty(&right.connection_id));
}

#[test]
fn diffs_merge_and_a_lag_or_reconnect_or_a_large_diff_is_a_snapshot() {
    let mut grid = Grid::open("p1");
    let id = grid
        .hello(&hello(1, None, &[]), Some(1))
        .unwrap()
        .connection_id;
    grid.paint(&id, 1, 0, "A");
    grid.paint(&id, 1, 0, "B");
    let first = grid.flush(&id, 0).unwrap();
    assert_eq!(first.kind, "diff");
    assert_eq!(first.text, "B");
    grid.ack(&id, first.seq);
    grid.paint(&id, 2, 0, "C");
    let second = grid.flush(&id, 10).unwrap();
    assert_eq!(second.kind, "diff");
    assert_eq!(second.text, "C");
    grid.ack(&id, second.seq);
    grid.paint(&id, 3, 0, "D");
    grid.paint(&id, 4, 0, "E");
    assert!(grid.flush(&id, 20).is_none());
    let coalesced = grid.flush(&id, 26).unwrap();
    assert_eq!(coalesced.kind, "diff");
    assert_eq!(coalesced.text, "E");
    grid.paint(&id, 5, 0, "F");
    assert!(grid.flush(&id, 26).is_none());
    assert!(grid.flush(&id, 400).is_none());
    let overdue = grid.flush(&id, 1000).unwrap();
    assert_eq!(overdue.kind, "snapshot", "an ack that never comes is lag");
    assert_eq!(overdue.text, "F");

    grid.ack(&id, overdue.seq);
    grid.paint(&id, 100, 0, "after another pane flooded");
    assert_eq!(grid.flush(&id, 1020).unwrap().kind, "diff");
    grid.ack(&id, 100);
    for seq in 101..=132 {
        grid.paint(&id, seq, 0, "coalesced");
    }
    assert_eq!(grid.flush(&id, 1040).unwrap().kind, "snapshot");

    let mut lagged = Grid::open("p1");
    let id = lagged
        .hello(&hello(1, None, &[]), Some(1))
        .unwrap()
        .connection_id;
    lagged.paint(&id, 40, 0, "Z");
    assert_eq!(lagged.flush(&id, 0).unwrap().kind, "snapshot");

    let mut again = Grid::open("p1");
    let id = again
        .hello(&hello(1, None, &[]), Some(1))
        .unwrap()
        .connection_id;
    again.paint(&id, 1, 0, "A");
    let sent = again.flush(&id, 0).unwrap();
    again.reconnect(&id);
    again.paint(&id, 2, 0, "B");
    let frame = again.flush(&id, 16).unwrap();
    assert_eq!(frame.kind, "snapshot");
    assert_ne!(frame.seq, sent.seq);

    let mut huge = Grid::open("p1");
    let id = huge
        .hello(&hello(1, None, &[]), Some(1))
        .unwrap()
        .connection_id;
    huge.paint(&id, 1, 0, &"x".repeat(2000));
    assert_eq!(huge.flush(&id, 0).unwrap().kind, "snapshot");
}

#[test]
fn scrollback_is_pulled_by_raw_off_and_is_not_pushed() {
    let mut grid = Grid::open("p1");
    let id = grid
        .hello(&hello(1, None, &[]), Some(1))
        .unwrap()
        .connection_id;
    grid.append_output("p1", b"hello world");
    let frame = grid.flush(&id, 0);
    assert!(frame.is_none() || !frame.unwrap().text.contains("hello world"));
    assert_eq!(grid.pane_scrollback("p1", 0, 5), (0, b"hello".to_vec()));

    // Old output goes, and a read says where what it returns begins.
    let line = [b'x'; 1 << 20];
    for _ in 0..20 {
        grid.append_output("p1", &line);
    }
    let total = 11 + 20 * line.len() as u64;
    let (from, kept) = grid.pane_scrollback("p1", 0, u64::MAX);
    assert_eq!(from + kept.len() as u64, total);
    assert!(kept.len() <= 8 << 20, "{}", kept.len());
    assert_eq!(grid.pane_scrollback("p1", total - 2, 9).1, b"xx");
}

#[test]
fn a_cell_carries_style_and_a_run_does_not_split_a_wide_glyph() {
    let mut screen = ptyra::Screen::new(1, 8);
    screen.feed(b"\x1b[1;4;38;2;1;2;3mX");
    let cell = screen.cell(0, 0);
    assert_eq!(cell.text, "X");
    assert!(cell.attrs.bold);
    assert_eq!(cell.underline, "single");
    assert_eq!(cell.fg, ptyra::frame::Color::Rgb(1, 2, 3));

    let wide = WireCell::new("你", 2);
    let mut spacer = WireCell::new("", 0);
    spacer.fg = ptyra::frame::Color::Rgb(9, 0, 0);
    let next = WireCell::new("B", 1);
    let runs = ptyra::frame::runs(&[wide, spacer, next]);
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].len(), 2);
    assert_eq!(runs[0][0].width, 2);
    assert_eq!(runs[0][1].width, 0);
}

#[test]
fn both_sockets_are_private_and_a_dump_is_json() {
    let dir = temp::dir();
    let control = dir.join(format!("ptyra-m11-{}-a.sock", std::process::id()));
    let grid = dir.join(format!("ptyra-m11-{}-b.sock", std::process::id()));
    let _control = bind_user_socket(&control).unwrap();
    let _grid = bind_user_socket(&grid).unwrap();
    for path in [&control, &grid] {
        let meta = std::fs::metadata(path).unwrap();
        assert_eq!(meta.mode() & 0o777, 0o600);
        assert_eq!(meta.uid(), unsafe { libc::getuid() });
    }
    let _ = std::fs::remove_file(&control);
    let _ = std::fs::remove_file(&grid);

    let dumped = dump(&ptyra::frame::ServerFrame::Snapshot(
        ptyra::frame::Snapshot {
            pane: "p1".into(),
            seq: 1,
            buffer: Buffer::Primary,
            rows: vec![vec![WireCell::new("你", 2)]],
            palette: vec![(1, 1, 2, 3)],
        },
    ));
    let value: serde_json::Value = serde_json::from_str(&dumped).unwrap();
    assert_eq!(value["pane"], "p1");
    assert_eq!(value["rows"][0][0]["text"], "你");
}

#[path = "support/temp.rs"]
mod temp;
