use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ptyra::{Bus, Index, Log, Stream};
use serde_json::{json, Value};

/// The most `pty_out` keeps on disk. The oldest chunks go first.
const OUTPUT_CAP: u64 = 256 * 1024 * 1024;

pub struct Store {
    log: Log,
    index: Rc<Index>,
    workspace: String,
    starts: HashMap<String, u64>,
    full: HashMap<String, bool>,
}

pub fn dir() -> PathBuf {
    match std::env::var("PTYRA_STATE") {
        Ok(path) if !path.is_empty() => PathBuf::from(path),
        _ => PathBuf::from(format!("/tmp/ptyra-{}.state", std::process::id())),
    }
}

impl Store {
    pub fn open(root: &Path, bus: &mut Bus) -> Self {
        fs::create_dir_all(root).expect("state");
        let mut log = if root.join("meta.json").exists() {
            Log::open(root)
        } else {
            Log::create(root, 64 * 1024)
        };
        log.set_cap(OUTPUT_CAP);
        let index = Rc::new(Index::open(&root.join("index.sqlite")));
        let mut store = Self {
            log,
            index,
            workspace: bus.workspace().to_string(),
            starts: HashMap::new(),
            full: HashMap::new(),
        };
        store.adopt();
        bus.resume_blocks(store.index.clone());
        store
    }

    pub fn out_len(&self) -> u64 {
        self.log.out_len()
    }

    pub fn append_out(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.log.append(Stream::Out, bytes);
        }
    }

    pub fn append_in(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.log.append(Stream::In, bytes);
        }
    }

    /// The emulator's replies to a pane's queries. They are input, but not typed (M33).
    pub fn terminal_in(&mut self, pane: &str, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.log.note_terminal(pane, self.log.in_len(), bytes.len());
            self.log.append(Stream::In, bytes);
        }
    }

    /// Input that went to a pane with echo off. The bytes and their length stay off disk.
    pub fn redact_in(&mut self, pane: &str) {
        self.log.note_redacted(pane);
    }

    /// Chat text typed into a pane. The bytes reach `pty_in`, marked `chat`.
    pub fn chat_in(&mut self, pane: &str, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.log.note_chat(pane, self.log.in_len(), bytes.len());
            self.log.append(Stream::In, bytes);
        }
    }

    /// A known idempotency key returns the stored block and writes nothing.
    pub fn replay(&self, line: &str) -> Option<String> {
        let value: Value = serde_json::from_str(line).ok()?;
        if value.get("method").and_then(|method| method.as_str()) != Some("block.run") {
            return None;
        }
        let key = value
            .get("params")
            .and_then(|params| params.get("idempotency_key"))
            .and_then(|key| key.as_str())
            .filter(|key| !key.is_empty())?;
        let id = self.log.known_key(key)?;
        let state = self
            .log
            .block(&id)
            .map(|block| block.state.clone())
            .unwrap_or_else(|| "finished".to_string());
        let rpc_id = value.get("id").cloned().unwrap_or(Value::Null);
        Some(
            json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "result": {"id": id, "state": state}
            })
            .to_string(),
        )
    }

    pub fn remember(&mut self, line: &str, response: &str) {
        let Ok(request) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if request.get("method").and_then(|method| method.as_str()) != Some("block.run") {
            return;
        }
        let Some(key) = request
            .get("params")
            .and_then(|params| params.get("idempotency_key"))
            .and_then(|key| key.as_str())
        else {
            return;
        };
        let Ok(response) = serde_json::from_str::<Value>(response) else {
            return;
        };
        if response.get("error").is_some() {
            return;
        }
        let Some(id) = response
            .get("result")
            .and_then(|result| result.get("id"))
            .and_then(|id| id.as_str())
        else {
            return;
        };
        self.log.remember_key(key, id);
    }

    pub fn sync(&mut self, pane: &str, rows: &[Value], at: u64) {
        let end = self.log.out_len();
        for row in rows {
            let Some(id) = row.get("id").and_then(|id| id.as_str()) else {
                continue;
            };
            let state = row
                .get("state")
                .and_then(|state| state.as_str())
                .unwrap_or("");
            let command = row
                .get("command_typed")
                .and_then(|command| command.as_str())
                .unwrap_or("");
            let fullscreen = row
                .get("fullscreen")
                .and_then(|flag| flag.as_bool())
                .unwrap_or(false);
            let exit = row.get("exit_code").and_then(|code| code.as_i64());
            // Aborting a nested shell can revisit finished rows. Their output ends are final.
            let protected = self
                .log
                .block(id)
                .is_some_and(|block| matches!(block.state.as_str(), "aborted" | "finished"));
            if protected {
                continue;
            }
            let start = *self.starts.entry(id.to_string()).or_insert(at);
            let out_end = if matches!(state, "finished" | "aborted") {
                Some(end)
            } else {
                None
            };
            let wrote = self.log.note_block(
                id,
                state,
                start,
                out_end,
                exit.map(|code| i32::try_from(code).unwrap_or(i32::MAX)),
                row,
            );
            let seen = self.full.get(id).copied().unwrap_or(false);
            if !wrote && (seen || !fullscreen) {
                continue;
            }
            self.full.insert(id.to_string(), fullscreen);
            self.index.note_block(
                self.log.block(id).expect("logged block"),
                &self.workspace,
                pane,
                command,
                fullscreen,
            );
        }
    }

    fn adopt(&mut self) {
        for block in self.log.rows() {
            self.starts
                .insert(block.id.clone(), block.out_start.unwrap_or(0));
            self.index
                .note_block(block, &self.workspace, "recovered", "", false);
        }
    }
}
