//! SQLite index over the pane logs. The chunk files stay the bytes.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use crate::derived_text;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS chunks (
  pane_id     TEXT NOT NULL,
  stream      TEXT NOT NULL,
  chunk_no    INTEGER NOT NULL,
  ts_ms       INTEGER NOT NULL,
  file_off    INTEGER NOT NULL,
  raw_off     INTEGER NOT NULL,
  raw_len     INTEGER NOT NULL,
  codec       TEXT NOT NULL,
  PRIMARY KEY (pane_id, stream, chunk_no)
);
CREATE TABLE IF NOT EXISTS workspaces (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,
  root        TEXT,
  created_at  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS tabs (
  id           TEXT PRIMARY KEY,
  workspace_id TEXT NOT NULL,
  title        TEXT,
  position     INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS panes (
  id           TEXT PRIMARY KEY,
  workspace_id TEXT NOT NULL,
  tab_id       TEXT NOT NULL,
  cwd          TEXT,
  repo_root    TEXT,
  host         TEXT,
  shell        TEXT,
  integration  INTEGER NOT NULL DEFAULT 0,
  alt_screen   INTEGER NOT NULL DEFAULT 0,
  created_at   INTEGER NOT NULL,
  ended_at     INTEGER
);
CREATE TABLE IF NOT EXISTS blocks (
  id               TEXT PRIMARY KEY,
  workspace_id     TEXT NOT NULL,
  pane_id          TEXT NOT NULL,
  parent_id        TEXT,
  state            TEXT NOT NULL,
  command_typed    TEXT,
  routed_by        TEXT,
  command_reported TEXT,
  report_verified  INTEGER NOT NULL DEFAULT 0,
  cwd              TEXT,
  shell            TEXT,
  host             TEXT,
  user_name        TEXT,
  started_at       INTEGER,
  ended_at         INTEGER,
  exit_code        INTEGER,
  via              TEXT,
  principal        TEXT,
  run_id           TEXT,
  idempotency_key  TEXT UNIQUE,
  out_start        INTEGER,
  out_end          INTEGER,
  fullscreen       INTEGER NOT NULL DEFAULT 0,
  truncated        INTEGER NOT NULL DEFAULT 0,
  output_available INTEGER NOT NULL DEFAULT 1,
  snapshot_ref     TEXT,
  meta             TEXT,
  derived_text     TEXT
);
CREATE TABLE IF NOT EXISTS occupants (
  name        TEXT PRIMARY KEY,
  pane_id     TEXT NOT NULL,
  kind        TEXT,
  state       TEXT NOT NULL,
  principal   TEXT,
  updated_at  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS asks (
  id            TEXT PRIMARY KEY,
  pane_id       TEXT NOT NULL,
  occupant_name TEXT,
  block_id      TEXT,
  prompt        TEXT NOT NULL,
  options_json  TEXT NOT NULL,
  state         TEXT NOT NULL,
  answer        TEXT,
  created_at    INTEGER NOT NULL,
  answered_at   INTEGER
);
CREATE TABLE IF NOT EXISTS pins (
  block_id TEXT PRIMARY KEY,
  bytes    BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS blocks_pane_out ON blocks (pane_id, out_start);
CREATE INDEX IF NOT EXISTS blocks_pane_started ON blocks (pane_id, started_at);
CREATE INDEX IF NOT EXISTS blocks_workspace_started ON blocks (workspace_id, started_at);
CREATE INDEX IF NOT EXISTS blocks_run ON blocks (run_id);
CREATE VIRTUAL TABLE IF NOT EXISTS blocks_fts USING fts5(
  block_id UNINDEXED,
  command_typed,
  prefix
);
"#;

const FTS_PREFIX: usize = 32;

pub struct Index {
    conn: Connection,
}

impl Index {
    pub fn open(path: &Path) -> Self {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path).expect("index");
        conn.execute_batch(SCHEMA).expect("schema");
        let index = Self { conn };
        if !index.columns("blocks").iter().any(|c| c == "routed_by") {
            index
                .conn
                .execute_batch("ALTER TABLE blocks ADD COLUMN routed_by TEXT")
                .expect("migrate routed_by");
        }
        let via_required: bool = index
            .conn
            .query_row(
                r#"SELECT "notnull" FROM pragma_table_info('blocks') WHERE name = 'via'"#,
                [],
                |row| row.get(0),
            )
            .expect("check via constraint");
        if via_required {
            // Old API defaults cannot be distinguished from real submissions.
            index
                .conn
                .execute_batch(
                    "BEGIN IMMEDIATE;
                     ALTER TABLE blocks RENAME COLUMN via TO old_via;
                     ALTER TABLE blocks ADD COLUMN via TEXT;
                     UPDATE blocks SET via = old_via;
                     ALTER TABLE blocks DROP COLUMN old_via;
                     COMMIT;",
                )
                .expect("migrate via");
        }
        index
    }

    pub fn columns(&self, table: &str) -> Vec<String> {
        let sql = match table {
            "chunks" | "workspaces" | "tabs" | "panes" | "blocks" | "occupants" | "asks" => {
                format!("PRAGMA table_info({table})")
            }
            _ => return Vec::new(),
        };
        let mut stmt = self.conn.prepare(&sql).expect("pragma");
        let mut rows = stmt.query([]).expect("rows");
        let mut names = Vec::new();
        while let Some(row) = rows.next().expect("row") {
            names.push(row.get(1).expect("name"));
        }
        names
    }

    pub fn fts_sql(&self) -> String {
        self.conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name = 'blocks_fts'",
                [],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .expect("fts")
            .flatten()
            .unwrap_or_default()
    }

    /// Indexes the command and a capped prefix of derived text. Fullscreen blocks are skipped.
    pub fn index_text(&self, id: &str, command: &str, derived: &str, fullscreen: bool) {
        if fullscreen {
            return;
        }
        let prefix = capped_prefix(derived);
        self.conn
            .execute(
                "INSERT INTO blocks_fts (block_id, command_typed, prefix) VALUES (?1, ?2, ?3)",
                params![id, command, prefix],
            )
            .expect("fts insert");
    }

    pub fn search(&self, query: &str) -> Vec<String> {
        if query.is_empty() {
            return Vec::new();
        }
        let mut stmt = self
            .conn
            .prepare("SELECT block_id FROM blocks_fts WHERE blocks_fts MATCH ?1 ORDER BY rowid")
            .expect("fts query");
        let Ok(rows) = stmt.query_map(params![query], |row| row.get::<_, String>(0)) else {
            return Vec::new();
        };
        rows.filter_map(|row| row.ok()).collect()
    }

    pub fn has_index(&self, name: &str) -> bool {
        self.conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = ?1",
                params![name],
                |_| Ok(()),
            )
            .optional()
            .expect("index lookup")
            .is_some()
    }

    #[allow(clippy::too_many_arguments)] // one argument per `blocks` column
    pub fn put_block(
        &self,
        id: &str,
        workspace: &str,
        pane: &str,
        out_start: i64,
        out_end: i64,
        started_at: i64,
        run_id: &str,
    ) {
        self.conn
            .execute(
                "INSERT INTO blocks (
                    id, workspace_id, pane_id, state, out_start, out_end, started_at, run_id
                 ) VALUES (?1, ?2, ?3, 'finished', ?4, ?5, ?6, ?7)",
                params![id, workspace, pane, out_start, out_end, started_at, run_id],
            )
            .expect("insert block");
    }

    pub fn set_command_typed(&self, id: &str, text: &str) {
        self.conn
            .execute(
                "UPDATE blocks SET command_typed = ?1 WHERE id = ?2",
                params![text, id],
            )
            .expect("command");
    }

    pub fn command_typed(&self, id: &str) -> Option<String> {
        self.conn
            .query_row(
                "SELECT command_typed FROM blocks WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .expect("command")
            .flatten()
    }

    pub fn count_id(&self, id: &str) -> i64 {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM blocks WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .expect("count")
    }

    /// Inserts block rows from `records.jsonl` text. An id that is already
    /// indexed is left as it is.
    pub fn recover_records(&self, text: &str) {
        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            if value.get("t").and_then(|kind| kind.as_str()) != Some("block") {
                continue;
            }
            let Some(id) = value.get("id").and_then(|id| id.as_str()) else {
                continue;
            };
            if value.get("clear").and_then(|flag| flag.as_bool()) == Some(true) {
                self.clear_block(id);
                continue;
            }
            let state = value
                .get("state")
                .and_then(|state| state.as_str())
                .unwrap_or("running");
            let out_start = value.get("out_start").and_then(|n| n.as_i64());
            let out_end = value.get("out_end").and_then(|n| n.as_i64());
            let exit_code = value.get("exit").and_then(|n| n.as_i64());
            self.conn
                .execute(
                    "INSERT INTO blocks (
                        id, workspace_id, pane_id, state, via, out_start, out_end, exit_code, routed_by, principal
                     ) VALUES (?1, 'recovered', 'recovered', ?2, ?7, ?3, ?4, ?5, ?6, ?8)
                     ON CONFLICT(id) DO UPDATE SET
                        routed_by=COALESCE(excluded.routed_by,blocks.routed_by),
                        via=COALESCE(?7,blocks.via), principal=COALESCE(?8,blocks.principal)",
                    params![id, state, out_start, out_end, exit_code,
                        value.get("routed_by").filter(|v| v.is_object()).map(ToString::to_string),
                        value["via"].as_str(), value["principal"].as_str()
                    ],
                )
                .expect("recover");
        }
    }

    pub(crate) fn last_block_id(&self) -> u64 {
        self.conn
            .query_row(
                "SELECT COALESCE(MAX(CAST(id AS INTEGER)), 0) FROM blocks",
                [],
                |row| row.get(0),
            )
            .expect("last block id")
    }

    // Live rows are already in the index too. Only read through the id seen at startup.
    pub(crate) fn previous_blocks(
        &self,
        last: u64,
        pane: Option<&str>,
        workspace: Option<&str>,
        since: Option<u64>,
        filter: Option<&str>,
    ) -> Vec<serde_json::Value> {
        let since = since.unwrap_or(0);
        if since >= last {
            return Vec::new();
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, state, command_typed, exit_code, fullscreen, via, principal, routed_by,
                    command_reported, report_verified
             FROM blocks WHERE CAST(id AS INTEGER) > ?1 AND CAST(id AS INTEGER) <= ?2
             AND (?3 IS NULL OR pane_id = ?3) AND (?4 IS NULL OR workspace_id = ?4)
             AND (?5 IS NULL OR state = ?5 OR (?5 = 'failed' AND state = 'finished' AND exit_code != 0))
             ORDER BY CAST(id AS INTEGER)"
        ).expect("block history");
        stmt.query_map(params![since, last, pane, workspace, filter], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "state": row.get::<_, String>(1)?,
                "command_typed": row.get::<_, Option<String>>(2)?,
                "exit_code": row.get::<_, Option<i32>>(3)?,
                "fullscreen": row.get::<_, bool>(4)?,
                "via": row.get::<_, Option<String>>(5)?,
                "principal": row.get::<_, Option<String>>(6)?,
                "routed_by": row.get::<_, Option<String>>(7)?.and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()),
                "command_reported": row.get::<_, Option<String>>(8)?,
                "report_verified": row.get::<_, bool>(9)?,
            }))
        }).expect("list history").collect::<Result<_,_>>().expect("read history")
    }

    pub fn ids_by_out_start(&self, pane: &str) -> Vec<String> {
        self.ids(
            "SELECT id FROM blocks WHERE pane_id = ?1 ORDER BY out_start",
            pane,
        )
    }

    pub fn ids_by_pane_started(&self, pane: &str) -> Vec<String> {
        self.ids(
            "SELECT id FROM blocks WHERE pane_id = ?1 ORDER BY started_at",
            pane,
        )
    }

    pub fn ids_by_workspace_started(&self, workspace: &str) -> Vec<String> {
        self.ids(
            "SELECT id FROM blocks WHERE workspace_id = ?1 ORDER BY started_at",
            workspace,
        )
    }

    pub fn ids_by_run(&self, run: &str) -> Vec<String> {
        self.ids("SELECT id FROM blocks WHERE run_id = ?1", run)
    }

    /// Stores derived text the first time. A later call, including one made
    /// after the pane was resized, does not replace it.
    pub fn cache_derived(&self, id: &str, bytes: &[u8], cols: u16, fullscreen: bool) {
        if self.derived(id).is_some() {
            return;
        }
        let Some(text) = derived_text(bytes, cols, fullscreen) else {
            return;
        };
        self.conn
            .execute(
                "UPDATE blocks SET derived_text = ?1 WHERE id = ?2",
                params![text, id],
            )
            .expect("derived");
    }

    pub fn derived(&self, id: &str) -> Option<String> {
        self.conn
            .query_row(
                "SELECT derived_text FROM blocks WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .expect("derived")
            .flatten()
    }

    pub fn pin(&self, id: &str, bytes: &[u8]) {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO pins (block_id, bytes) VALUES (?1, ?2)",
                params![id, bytes],
            )
            .expect("pin");
    }

    pub fn pin_bytes(&self, id: &str) -> Option<Vec<u8>> {
        self.conn
            .query_row(
                "SELECT bytes FROM pins WHERE block_id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .expect("pin bytes")
    }

    /// Drops a chunk range. A pinned block keeps its copy. A neighbor whose
    /// bytes lived in that range is cleared.
    pub fn drop_range(&self, start: i64, end: i64) {
        let ranges: Vec<(String, i64, i64)> = {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT id, out_start, out_end FROM blocks
                     WHERE out_start IS NOT NULL AND out_end IS NOT NULL",
                )
                .expect("ranges");
            let mut rows = stmt.query([]).expect("rows");
            let mut found = Vec::new();
            while let Some(row) = rows.next().expect("row") {
                found.push((
                    row.get(0).expect("id"),
                    row.get(1).expect("from"),
                    row.get(2).expect("to"),
                ));
            }
            found
        };
        for (id, from, to) in ranges {
            if to <= start || from >= end || self.pin_bytes(&id).is_some() {
                continue;
            }
            self.clear_block(&id);
        }
    }

    pub fn output_row(&self, id: &str) -> Option<(bool, Option<i64>, Option<i64>)> {
        self.conn
            .query_row(
                "SELECT output_available, out_start, out_end FROM blocks WHERE id = ?1",
                params![id],
                |row| Ok((row.get::<_, i64>(0)? != 0, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .expect("output row")
    }

    fn clear_block(&self, id: &str) {
        self.conn
            .execute(
                "UPDATE blocks SET output_available = 0, out_start = NULL, out_end = NULL WHERE id = ?1",
                params![id],
            )
            .expect("clear");
    }

    /// Inserts or updates a block from the live session. Fullscreen blocks stay out of search.
    pub fn note_block(
        &self,
        block: &crate::log::BlockRow,
        workspace: &str,
        pane: &str,
        command: &str,
        fullscreen: bool,
    ) {
        let id = block.id.as_str();
        let state = block.state.as_str();
        let offset = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        if id.is_empty() {
            return;
        }
        self.conn
            .execute(
                "INSERT OR IGNORE INTO blocks (
                    id, workspace_id, pane_id, state, via, command_typed, fullscreen
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id,
                    workspace,
                    pane,
                    state,
                    block.via,
                    command,
                    fullscreen as i64
                ],
            )
            .expect("insert block");
        self.conn
            .execute(
                "UPDATE blocks SET
                    state = ?2, routed_by = ?8, via = COALESCE(?9, via), principal = COALESCE(?10, principal),
                    command_typed = CASE WHEN ?3 = '' THEN command_typed ELSE ?3 END,
                    out_start = COALESCE(?4, out_start),
                    out_end = COALESCE(?5, out_end),
                    exit_code = COALESCE(?6, exit_code),
                    fullscreen = CASE WHEN ?7 = 1 THEN 1 ELSE fullscreen END
                 WHERE id = ?1",
                params![
                    id,
                    state,
                    command,
                    block.out_start.map(offset),
                    block.out_end.map(offset),
                    block.exit_code,
                    fullscreen as i64,
                    block.routed_by.as_ref().map(ToString::to_string),
                    block.via,
                    block.principal
                ],
            )
            .expect("update block");
        if command.is_empty() || fullscreen || !matches!(state, "finished" | "aborted") {
            return;
        }
        if self.marked_fullscreen(id) || self.fts_has(id) {
            return;
        }
        self.index_text(id, command, "", false);
    }

    fn marked_fullscreen(&self, id: &str) -> bool {
        self.conn
            .query_row(
                "SELECT fullscreen FROM blocks WHERE id = ?1",
                params![id],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .expect("fullscreen")
            .unwrap_or(0)
            != 0
    }

    fn fts_has(&self, id: &str) -> bool {
        self.conn
            .query_row(
                "SELECT 1 FROM blocks_fts WHERE block_id = ?1",
                params![id],
                |_| Ok(()),
            )
            .optional()
            .expect("fts row")
            .is_some()
    }

    fn ids(&self, sql: &str, key: &str) -> Vec<String> {
        let mut stmt = self.conn.prepare(sql).expect("list");
        let rows = stmt.query_map(params![key], |row| row.get(0)).expect("map");
        rows.filter_map(|row| row.ok()).collect()
    }
}

fn capped_prefix(text: &str) -> &str {
    if text.len() <= FTS_PREFIX {
        return text;
    }
    let mut end = FTS_PREFIX;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
