use ptyra::frame::{
    decode_all, encode, wrap, Buffer, FrameError, GridDiff, RowSpan, ServerFrame, Snapshot,
    WireCell,
};
use serde::Serialize;

fn wide_row() -> Vec<WireCell> {
    vec![
        WireCell::new("A", 1),
        WireCell::new("你", 2),
        WireCell::new("", 0),
        WireCell::new("B", 1),
    ]
}

fn snapshot() -> Snapshot {
    Snapshot {
        pane: "p1".into(),
        seq: 7,
        buffer: Buffer::Primary,
        rows: vec![wide_row()],
        palette: Vec::new(),
    }
}

#[test]
fn snapshot_and_diff_round_trip_with_buffer_and_wide_glyph() {
    let snapshot = ServerFrame::Snapshot(snapshot());
    let diff = ServerFrame::GridDiff(GridDiff {
        pane: "p1".into(),
        seq: 8,
        base_seq: 7,
        buffer: Buffer::Alt,
        rows: vec![RowSpan {
            y: 0,
            cells: wide_row(),
        }],
    });
    let mut bytes = encode(&snapshot).unwrap();
    bytes.extend(encode(&diff).unwrap());
    assert_eq!(decode_all(&bytes).unwrap(), vec![snapshot, diff]);
}

#[test]
fn unknown_type_is_skipped_and_the_next_frame_remains() {
    let mut bytes = wrap(99, b"ignore-me").unwrap();
    bytes.extend(encode(&ServerFrame::Snapshot(snapshot())).unwrap());
    let frames = decode_all(&bytes).unwrap();
    assert_eq!(frames.len(), 1);
    match &frames[0] {
        ServerFrame::Snapshot(frame) => assert_eq!(frame.buffer, Buffer::Primary),
        other => panic!("expected a snapshot, got {other:?}"),
    }
}

#[test]
fn unknown_field_is_kept_by_being_ignored() {
    #[derive(Serialize)]
    struct Ahead {
        pane: String,
        seq: u64,
        buffer: Buffer,
        rows: Vec<Vec<WireCell>>,
        future: u32,
    }
    let mut payload = Vec::new();
    ciborium::into_writer(
        &Ahead {
            pane: "p1".into(),
            seq: 7,
            buffer: Buffer::Primary,
            rows: vec![wide_row()],
            future: 1,
        },
        &mut payload,
    )
    .unwrap();
    let frames = decode_all(&wrap(1, &payload).unwrap()).unwrap();
    assert_eq!(frames, vec![ServerFrame::Snapshot(snapshot())]);
}

#[test]
fn oversized_length_is_rejected_without_reading_a_body() {
    let mut bytes = (16 * 1024 * 1024 + 1u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(&1u16.to_le_bytes());
    assert_eq!(decode_all(&bytes), Err(FrameError::TooLarge));
}
