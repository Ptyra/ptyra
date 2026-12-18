use std::fs;
use std::path::PathBuf;

use ptyra::{KeyResult, Log, Stream};

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn streams_are_chunked_and_block_offsets_are_uncompressed() {
    let dir = scratch("chunks");
    let mut log = Log::create(&dir, 4);
    log.append(Stream::Out, b"abcdef");
    log.append(Stream::In, b"ls\n");

    let out = log.chunks(Stream::Out);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].raw_off, 0);
    assert_eq!(out[0].raw_len, 4);
    assert_eq!(out[1].raw_off, 4);
    assert_eq!(out[1].raw_len, 2);
    assert_eq!(log.read(Stream::Out, 3, 6), b"def");
    assert_eq!(log.chunks(Stream::In).len(), 1);
    assert_eq!(log.chunks(Stream::In)[0].raw_off, 0);
    assert_eq!(log.read(Stream::In, 0, 3), b"ls\n");

    let id = log.begin_block();
    assert!(
        log.durable_record().contains(&format!("\"id\":\"{id}\"")),
        "block id is only in memory"
    );
    log.append(Stream::Out, b"ok");
    log.finish_block(&id, Some(0));
    let block = log.block(&id).unwrap();
    assert_eq!(block.out_end.unwrap() - block.out_start.unwrap(), 2);
    assert_eq!(
        log.read(
            Stream::Out,
            block.out_start.unwrap(),
            block.out_end.unwrap()
        ),
        b"ok"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn restart_aborts_running_blocks_and_does_not_repeat_a_key() {
    let dir = scratch("restart");
    let finished;
    let running;
    {
        let mut log = Log::create(&dir, 8);
        finished = log.begin_block();
        assert!(matches!(log.submit_keyed("k1", "ls"), KeyResult::Wrote(_)));
        log.append(Stream::Out, b"done");
        log.finish_block(&finished, Some(0));
        running = log.begin_block();
        log.append(Stream::Out, b"partial");
    }

    let mut log = Log::open(&dir);
    assert_eq!(log.block(&finished).unwrap().state, "finished");
    assert_eq!(log.read_output(&finished).as_deref(), Some(&b"done"[..]));
    assert_eq!(log.block(&running).unwrap().state, "aborted");
    assert_eq!(log.read_output(&running).as_deref(), Some(&b"partial"[..]));
    assert!(log
        .durable_record()
        .contains(&format!("\"id\":\"{finished}\"")));

    let before = log.in_len();
    assert_eq!(log.submit_keyed("k1", "ls"), KeyResult::Replay(finished));
    assert_eq!(log.in_len(), before);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn retention_drops_old_and_oversized_chunks() {
    let dir = scratch("retain");
    let mut log = Log::create(&dir, 4);
    log.set_now(1_000);
    log.append(Stream::Out, b"OLD!");
    log.set_now(9_000);
    log.append(Stream::Out, b"NEW!");
    log.retain(100, Some(5_000));
    assert_eq!(log.chunks(Stream::Out).len(), 1);
    assert_eq!(log.read(Stream::Out, 4, 8), b"NEW!");

    log.append(Stream::Out, b"MORE");
    log.retain(4, None);
    assert_eq!(log.chunks(Stream::Out).len(), 1);
    assert_eq!(log.chunks(Stream::Out)[0].raw_len, 4);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_pin_keeps_its_range_and_not_the_neighbor() {
    let dir = scratch("pin");
    let mut log = Log::create(&dir, 8);
    let left = log.begin_block();
    log.append(Stream::Out, b"AAAA");
    log.finish_block(&left, Some(0));
    let right = log.begin_block();
    log.append(Stream::Out, b"BBBB");
    log.finish_block(&right, Some(0));
    assert_eq!(log.chunks(Stream::Out).len(), 1);

    log.pin_block(&left);
    log.retain(0, None);

    assert_eq!(log.read_output(&left).as_deref(), Some(&b"AAAA"[..]));
    let right_row = log.block(&right).unwrap();
    assert!(!right_row.output_available);
    assert_eq!(right_row.out_start, None);
    assert_eq!(right_row.out_end, None);
    let pin = fs::read(dir.join("pins").join(&left)).unwrap();
    assert_eq!(pin, b"AAAA");
    let _ = fs::remove_dir_all(&dir);
}

#[path = "support/temp.rs"]
mod temp;
