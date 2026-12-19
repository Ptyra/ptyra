use std::fs;

use ptyra::{derived_text, Index, Log};

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = temp::dir().join(format!("ptyra-index-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn has(index: &Index, table: &str, column: &str) -> bool {
    index.columns(table).iter().any(|name| name == column)
}

#[test]
fn the_index_has_the_section_12_tables() {
    let dir = scratch("schema");
    let index = Index::open(&dir.join("index.sqlite"));
    for column in [
        "pane_id", "stream", "chunk_no", "ts_ms", "file_off", "raw_off", "raw_len", "codec",
    ] {
        assert!(has(&index, "chunks", column), "{column}");
    }
    for column in ["id", "name", "root", "created_at"] {
        assert!(has(&index, "workspaces", column), "{column}");
    }
    for column in ["id", "workspace_id", "title", "position"] {
        assert!(has(&index, "tabs", column), "{column}");
    }
    for column in [
        "id",
        "workspace_id",
        "tab_id",
        "cwd",
        "repo_root",
        "host",
        "shell",
        "integration",
        "alt_screen",
        "created_at",
        "ended_at",
    ] {
        assert!(has(&index, "panes", column), "{column}");
    }
    for column in [
        "id",
        "workspace_id",
        "pane_id",
        "parent_id",
        "state",
        "command_typed",
        "command_reported",
        "report_verified",
        "cwd",
        "shell",
        "host",
        "user_name",
        "started_at",
        "ended_at",
        "exit_code",
        "via",
        "principal",
        "run_id",
        "idempotency_key",
        "out_start",
        "out_end",
        "fullscreen",
        "truncated",
        "output_available",
        "snapshot_ref",
        "meta",
        "derived_text",
    ] {
        assert!(has(&index, "blocks", column), "{column}");
    }
    for column in [
        "name",
        "pane_id",
        "kind",
        "state",
        "principal",
        "updated_at",
    ] {
        assert!(has(&index, "occupants", column), "{column}");
    }
    for column in [
        "id",
        "pane_id",
        "occupant_name",
        "block_id",
        "prompt",
        "options_json",
        "state",
        "answer",
        "created_at",
        "answered_at",
    ] {
        assert!(has(&index, "asks", column), "{column}");
    }
    assert!(index.has_index("blocks_pane_out"));
    assert!(index.has_index("blocks_pane_started"));
    assert!(index.has_index("blocks_workspace_started"));
    assert!(index.has_index("blocks_run"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn recovery_keeps_the_id_from_the_durable_stream() {
    let dir = scratch("recover");
    let mut log = Log::create(&dir, 64);
    let id = log.begin_block();
    log.finish_block(&id, Some(0));
    drop(log);

    let index = Index::open(&dir.join("index.sqlite"));
    index.put_block("kept", "w", "p", 0, 1, 1, "run");
    index.set_command_typed("kept", "keep");
    let records = fs::read_to_string(dir.join("records.jsonl")).unwrap();
    let extra = format!("{records}{{\"t\":\"block\",\"id\":\"kept\",\"state\":\"running\",\"command_typed\":\"other\"}}\n");
    index.recover_records(&extra);
    index.recover_records(&extra);

    assert_eq!(index.count_id(&id), 1);
    assert_eq!(index.count_id("kept"), 1);
    assert_eq!(index.command_typed("kept").as_deref(), Some("keep"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn lookup_follows_out_start_and_the_list_indexes() {
    let dir = scratch("order");
    let index = Index::open(&dir.join("index.sqlite"));
    index.put_block("later", "w", "p", 30, 40, 2, "run");
    index.put_block("earlier", "w", "p", 10, 20, 1, "run");
    assert_eq!(
        index.ids_by_out_start("p"),
        vec!["earlier".to_string(), "later".to_string()]
    );
    assert_eq!(
        index.ids_by_pane_started("p"),
        vec!["earlier".to_string(), "later".to_string()]
    );
    assert_eq!(
        index.ids_by_workspace_started("w"),
        vec!["earlier".to_string(), "later".to_string()]
    );
    assert_eq!(index.ids_by_run("run").len(), 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn derived_text_stays_cached_when_the_pane_is_resized() {
    let dir = scratch("derived");
    let index = Index::open(&dir.join("index.sqlite"));
    index.put_block("b", "w", "p", 0, 12, 1, "run");
    index.cache_derived("b", b"hello\rworld\n", 80, false);
    let cached = index.derived("b").unwrap();
    assert_eq!(cached, derived_text(b"hello\rworld\n", 80, false).unwrap());
    index.cache_derived("b", b"abcdefgh", 4, false);
    assert_eq!(index.derived("b").as_deref(), Some(cached.as_str()));

    index.put_block("full", "w", "p", 0, 6, 2, "run");
    index.cache_derived("full", b"secret", 80, true);
    assert!(index.derived("full").is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_pin_keeps_its_bytes_and_the_neighbor_is_cleared() {
    let dir = scratch("pin");
    let index = Index::open(&dir.join("index.sqlite"));
    index.put_block("left", "w", "p", 0, 4, 1, "run");
    index.put_block("right", "w", "p", 4, 8, 2, "run");
    index.pin("left", b"AAAA");
    index.drop_range(0, 8);

    assert_eq!(index.pin_bytes("left").as_deref(), Some(&b"AAAA"[..]));
    let (available, start, end) = index.output_row("right").unwrap();
    assert!(!available);
    assert_eq!(start, None);
    assert_eq!(end, None);
    let (left_available, left_start, _) = index.output_row("left").unwrap();
    assert!(left_available);
    assert_eq!(left_start, Some(0));
    let _ = fs::remove_dir_all(&dir);
}

#[path = "support/temp.rs"]
mod temp;

#[test]
fn migrating_via_preserves_old_values_and_allows_unsubmitted_blocks() {
    let path = scratch("via").join("index.sqlite");
    drop(Index::open(&path));
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "ALTER TABLE blocks DROP COLUMN via;
         ALTER TABLE blocks ADD COLUMN via TEXT NOT NULL;
         INSERT INTO blocks (id, workspace_id, pane_id, state, via) VALUES
            ('old-api', 'w', 'p', 'aborted', 'api'),
            ('old-client', 'w', 'p', 'finished', 'client');",
    )
    .unwrap();

    let index = Index::open(&path);
    index.put_block("new", "w", "p", 0, 1, 1, "run");
    index.recover_records(r#"{"t":"block","id":"recovered","state":"aborted"}"#);
    let via = |id: &str| {
        db.query_row("SELECT via FROM blocks WHERE id=?1", [id], |row| {
            row.get::<_, Option<String>>(0)
        })
        .unwrap()
    };
    assert_eq!(via("old-api").as_deref(), Some("api"));
    assert_eq!(via("old-client").as_deref(), Some("client"));
    assert_eq!(via("new"), None);
    assert_eq!(via("recovered"), None);
}

#[test]
fn routed_author_survives_restart_and_index_migration() {
    let dir = scratch("routed");
    let path = dir.join("index.sqlite");
    let author = serde_json::json!({"via":"client","principal":"native"});
    let mut log = Log::create(&dir, 1024);
    log.note_block(
        "mixed",
        "running",
        0,
        None,
        None,
        &serde_json::json!({"via":"client","principal":"alice","routed_by":author}),
    );
    drop(log);
    let log = Log::open(&dir);
    assert_eq!(
        log.block("mixed").unwrap().routed_by.as_ref(),
        Some(&author)
    );
    drop(Index::open(&path));
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("ALTER TABLE blocks DROP COLUMN routed_by")
        .unwrap();
    Index::open(&path).recover_records(&log.durable_record());
    let stored: String = rusqlite::Connection::open(path)
        .unwrap()
        .query_row(
            "SELECT routed_by FROM blocks WHERE id='mixed' AND via='client' AND principal='alice'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored, author.to_string());
}
