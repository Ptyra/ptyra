use std::fs;
use std::path::PathBuf;

use ptyra::blocks::Machine;
use ptyra::frame::{self, ServerFrame};
use ptyra::{Index, Log, Stream};

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m14-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn search_indexes_the_command_and_a_capped_prefix_and_skips_fullscreen() {
    let dir = scratch("fts");
    let index = Index::open(&dir.join("index.sqlite"));
    let sql = index.fts_sql();
    assert!(sql.to_lowercase().contains("fts5"), "{sql}");
    assert!(!sql.to_lowercase().contains("contentless"), "{sql}");
    assert!(!sql.contains("content="), "{sql}");
    assert!(index
        .columns("blocks")
        .iter()
        .any(|name| name == "command_typed"));
    assert!(index
        .columns("blocks")
        .iter()
        .any(|name| name == "derived_text"));

    let mut derived = "headword ".to_string();
    derived.push_str(&"x".repeat(80));
    derived.push_str(" LATEWORD");
    index.index_text("1", "cargo build", "compiled clean", false);
    index.index_text("2", "make", &derived, false);
    index.index_text("3", "secret-full", "hidden-on-alt", true);

    assert_eq!(index.search("cargo"), vec!["1".to_string()]);
    assert_eq!(index.search("compiled"), vec!["1".to_string()]);
    assert_eq!(index.search("headword"), vec!["2".to_string()]);
    assert!(index.search("LATEWORD").is_empty());
    assert!(index.search("secret-full").is_empty());
    assert!(index.search("hidden-on-alt").is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_image_is_its_own_capped_frame_and_a_v1_client_skips_it() {
    let png = b"PNGDATA";
    let image = frame::encode_image("p1", 1, png).unwrap();
    let too_big = vec![0u8; frame::IMAGE_CAP + 1];
    assert!(frame::encode_image("p1", 2, &too_big).is_err());

    let mut screen = ptyra::Screen::new(2, 8);
    screen.feed(b"hi");
    let snapshot = screen.snapshot("p1", 1);
    let grid = frame::encode(&ServerFrame::Snapshot(snapshot)).unwrap();
    let mut stream = grid;
    stream.extend_from_slice(&image);

    let frames = frame::decode_all(&stream).unwrap();
    assert!(matches!(frames[0], ServerFrame::Snapshot(_)));
    match &frames[1] {
        ServerFrame::Image(frame) => assert_eq!(frame.bytes, png),
        other => panic!("image frame was stored as {other:?}"),
    }
    assert!(frame::decode_v1(&stream)
        .unwrap()
        .iter()
        .all(|frame| { !matches!(frame, ServerFrame::Image(_)) }));
    let dumped = frame::dump(&frames[0]);
    assert!(!dumped.contains("PNGDATA"));
}

#[test]
fn asciicast_export_reads_the_log_and_leaves_the_chunk_table() {
    let dir = scratch("cast");
    let mut log = Log::create(&dir, 8);
    log.append(Stream::Out, b"hello cast");
    let cast = log.export_cast();
    assert!(cast.contains("\"version\":2"), "{cast}");
    assert!(cast.contains("hello cast"), "{cast}");
    assert_eq!(log.read(Stream::Out, 0, 10), b"hello cast");
    assert!(!log.chunks(Stream::Out).is_empty());
    assert!(!dir.join("out.cast").exists());
    let names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names
        .iter()
        .any(|name| name.contains("pty_out") || name == "records.jsonl"));
    assert!(names.iter().all(|name| !name.ends_with(".cast")));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn meta_lands_after_the_block_finishes_and_does_not_delay_d() {
    let mut machine = Machine::new();
    machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;C\x07");
    assert!(!machine.enrich("1", "git dirty"));
    assert!(machine.meta("1").is_none());

    machine.feed(b"\x1b]133;D;0\x07");
    assert_eq!(machine.blocks()[0].state, "finished");
    assert!(machine.meta("1").is_none());
    assert!(machine.enrich("1", "git dirty"));
    assert_eq!(machine.meta("1"), Some("git dirty"));

    machine.feed(b"\x1b]133;A\x07\x1b]133;C\x07");
    machine.abort_live();
    assert_eq!(machine.blocks().last().unwrap().state, "aborted");
    assert!(machine.enrich("2", "stopped"));
    assert_eq!(machine.meta("2"), Some("stopped"));
}

#[path = "support/temp.rs"]
mod temp;
