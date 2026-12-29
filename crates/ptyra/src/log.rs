//! Chunked `pty_out` and `pty_in` logs. Block ids live in `records.jsonl`
//! beside the chunks, so a restart can rebuild them.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// Which byte stream a chunk belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Out,
    In,
}

impl Stream {
    fn tag(self) -> &'static str {
        match self {
            Stream::Out => "pty_out",
            Stream::In => "pty_in",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "pty_out" => Some(Stream::Out),
            "pty_in" => Some(Stream::In),
            _ => None,
        }
    }
}

/// One sealed or open span of a stream. `raw_off` is the uncompressed offset.
#[derive(Clone, Debug)]
pub struct ChunkMeta {
    pub chunk_no: u64,
    pub raw_off: u64,
    pub raw_len: u64,
    pub ts_ms: u64,
}

/// A block row rebuilt from the record stream.
#[derive(Clone, Debug)]
pub struct BlockRow {
    pub id: String,
    pub state: String,
    pub out_start: Option<u64>,
    pub out_end: Option<u64>,
    pub exit_code: Option<i32>,
    pub output_available: bool,
    pub via: Option<String>,
    pub principal: Option<String>,
    pub routed_by: Option<Value>,
}

/// What `submit_keyed` did with an idempotency key.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyResult {
    Wrote(String),
    Replay(String),
}

struct Fact {
    stream: Stream,
    no: u64,
    raw_off: u64,
    ts: u64,
    dropped: bool,
    dropped_len: u64,
}

/// Append-only pane log in `root`.
pub struct Log {
    root: PathBuf,
    chunk_size: u64,
    now_ms: u64,
    next_id: u64,
    out_len: u64,
    in_len: u64,
    out_next: u64,
    in_next: u64,
    out_chunks: Vec<ChunkMeta>,
    in_chunks: Vec<ChunkMeta>,
    blocks: Vec<BlockRow>,
    keys: HashMap<String, String>,
    pins: HashSet<String>,
    cap: Option<u64>,
    /// Open append handles: `records.jsonl`, and the last chunk of each stream by
    /// number. Reopening a file for every append was a cost per pass (M36).
    records: std::cell::RefCell<Option<File>>,
    tails: [Option<(u64, File)>; 2],
}

impl Log {
    pub fn create(root: &Path, chunk_size: u64) -> Self {
        assert!(chunk_size > 0, "chunk size");
        fs::create_dir_all(root).expect("log dir");
        fs::write(
            root.join("meta.json"),
            json!({"chunk_size": chunk_size}).to_string(),
        )
        .expect("meta");
        Self::open(root)
    }

    /// Opens a log and marks leftover live blocks aborted.
    pub fn open(root: &Path) -> Self {
        let meta: Value =
            serde_json::from_str(&fs::read_to_string(root.join("meta.json")).expect("meta"))
                .expect("meta json");
        let chunk_size = meta["chunk_size"].as_u64().expect("chunk_size");
        let mut log = Self {
            root: root.to_path_buf(),
            chunk_size,
            now_ms: 0,
            next_id: 0,
            out_len: 0,
            in_len: 0,
            out_next: 0,
            in_next: 0,
            out_chunks: Vec::new(),
            in_chunks: Vec::new(),
            blocks: Vec::new(),
            keys: HashMap::new(),
            pins: HashSet::new(),
            cap: None,
            records: std::cell::RefCell::new(None),
            tails: [None, None],
        };
        log.replay();
        log.abort_live();
        log
    }

    pub fn set_now(&mut self, ms: u64) {
        self.now_ms = ms;
    }

    /// Raw bytes stay in the log, and the log stays within `max_bytes`.
    pub fn set_cap(&mut self, max_bytes: u64) {
        self.cap = Some(max_bytes);
    }

    /// Asciicast text built from the output chunks. Nothing is written over the chunk table.
    pub fn export_cast(&self) -> String {
        let bytes = self.read(Stream::Out, 0, self.out_len);
        let text = String::from_utf8_lossy(&bytes);
        let payload = serde_json::to_string(text.as_ref()).unwrap_or_else(|_| "\"\"".to_string());
        format!("{{\"version\":2,\"width\":80,\"height\":24}}\n[0.0,\"o\",{payload}]\n")
    }

    pub fn chunks(&self, stream: Stream) -> &[ChunkMeta] {
        match stream {
            Stream::Out => &self.out_chunks,
            Stream::In => &self.in_chunks,
        }
    }

    pub fn block(&self, id: &str) -> Option<&BlockRow> {
        self.blocks.iter().find(|block| block.id == id)
    }

    pub fn in_len(&self) -> u64 {
        self.in_len
    }

    pub fn out_len(&self) -> u64 {
        self.out_len
    }

    pub fn rows(&self) -> &[BlockRow] {
        &self.blocks
    }

    pub fn known_key(&self, key: &str) -> Option<String> {
        self.keys.get(key).cloned()
    }

    /// Records an idempotency key. A key that is already stored is left as it is.
    pub fn remember_key(&mut self, key: &str, id: &str) {
        if key.is_empty() || id.is_empty() || self.keys.contains_key(key) {
            return;
        }
        self.keys.insert(key.to_string(), id.to_string());
        self.write_record(json!({"t": "key", "key": key, "id": id}));
    }

    /// Writes a block row. A finished or aborted row is not moved back to a live state.
    pub fn note_block(
        &mut self,
        id: &str,
        state: &str,
        out_start: u64,
        out_end: Option<u64>,
        exit_code: Option<i32>,
        row: &Value,
    ) -> bool {
        let via = row["via"].as_str();
        let principal = row["principal"].as_str();
        let routed_by = row.get("routed_by").filter(|v| v.is_object());
        if id.is_empty() {
            return false;
        }
        if let Some(block) = self.block(id) {
            if block.state == "aborted" {
                return false;
            }
            if block.state == "finished" && state != "finished" {
                return false;
            }
            if block.state == state
                && block.out_start == Some(out_start)
                && block.out_end == out_end
                && block.exit_code == exit_code
                && block.via.as_deref() == via
                && block.principal.as_deref() == principal
                && block.routed_by.as_ref() == routed_by
            {
                return false;
            }
        }
        let value = json!({
            "t": "block",
            "id": id,
            "state": state,
            "out_start": out_start,
            "out_end": out_end,
            "exit": exit_code,
            "via": via,
            "principal": principal,
            "routed_by": routed_by,
        });
        self.write_record(value.clone());
        self.upsert_block(&value);
        true
    }

    pub fn durable_record(&self) -> String {
        fs::read_to_string(self.root.join("records.jsonl")).unwrap_or_default()
    }

    pub fn append(&mut self, stream: Stream, bytes: &[u8]) {
        let chunks = self.out_next;
        let mut rest = bytes;
        while !rest.is_empty() {
            self.ensure_room(stream);
            let room = self.chunk_size - self.last(stream).raw_len;
            let n = usize::try_from(room).unwrap_or(usize::MAX).min(rest.len());
            self.write_at_end(stream, &rest[..n]);
            rest = &rest[n..];
        }
        if self.out_next != chunks {
            if let Some(max) = self.cap {
                self.retain(max, None);
            }
        }
    }

    pub fn read(&self, stream: Stream, start: u64, end: u64) -> Vec<u8> {
        let mut out = Vec::new();
        for chunk in self.chunks(stream) {
            let from = chunk.raw_off;
            let to = from + chunk.raw_len;
            let lo = start.max(from);
            let hi = end.min(to);
            if lo >= hi {
                continue;
            }
            let file = fs::read(self.chunk_path(stream, chunk.chunk_no)).expect("chunk");
            let a = usize::try_from(lo - from).unwrap();
            let b = usize::try_from(hi - from).unwrap();
            out.extend_from_slice(&file[a..b]);
        }
        out
    }

    pub fn begin_block(&mut self) -> String {
        self.next_id += 1;
        let id = self.next_id.to_string();
        let out_start = self.out_len;
        self.blocks.push(BlockRow {
            id: id.clone(),
            state: "running".into(),
            out_start: Some(out_start),
            out_end: None,
            exit_code: None,
            output_available: true,
            via: None,
            principal: None,
            routed_by: None,
        });
        self.write_record(json!({
            "t": "block",
            "id": id,
            "state": "running",
            "out_start": out_start,
            "output_available": true
        }));
        id
    }

    pub fn finish_block(&mut self, id: &str, exit_code: Option<i32>) {
        let end = self.out_len;
        let block = self
            .blocks
            .iter_mut()
            .find(|block| block.id == id)
            .expect("block");
        block.state = "finished".into();
        block.out_end = Some(end);
        block.exit_code = exit_code;
        self.write_record(json!({
            "t": "block",
            "id": id,
            "state": "finished",
            "out_end": end,
            "exit": exit_code
        }));
    }

    pub fn submit_keyed(&mut self, key: &str, command: &str) -> KeyResult {
        if let Some(id) = self.keys.get(key).cloned() {
            return KeyResult::Replay(id);
        }
        let live = self
            .blocks
            .iter()
            .rev()
            .find(|block| matches!(block.state.as_str(), "prompt" | "input" | "running"))
            .map(|block| block.id.clone());
        let id = match live {
            Some(id) => id,
            None => self.begin_block(),
        };
        self.keys.insert(key.to_string(), id.clone());
        self.write_record(json!({"t": "key", "key": key, "id": id}));
        let mut line = command.as_bytes().to_vec();
        line.push(b'\n');
        self.append(Stream::In, &line);
        KeyResult::Wrote(id)
    }

    pub fn read_output(&self, id: &str) -> Option<Vec<u8>> {
        let block = self.block(id)?;
        if !block.output_available {
            return None;
        }
        let start = block.out_start?;
        let end = block.out_end?;
        if self.covers(start, end) {
            return Some(self.read(Stream::Out, start, end));
        }
        fs::read(self.root.join("pins").join(id)).ok()
    }

    pub fn pin_block(&mut self, id: &str) {
        let (start, end) = {
            let block = self.block(id).expect("block");
            (block.out_start.expect("start"), block.out_end.expect("end"))
        };
        let bytes = self.read(Stream::Out, start, end);
        let dir = self.root.join("pins");
        fs::create_dir_all(&dir).expect("pins");
        fs::write(dir.join(id), &bytes).expect("pin");
        self.pins.insert(id.to_string());
        self.write_record(json!({"t": "pin", "id": id}));
    }

    /// Drops `pty_out` chunks older than `max_age_ms` and then the oldest
    /// chunks until the stream fits in `max_bytes`.
    pub fn retain(&mut self, max_bytes: u64, max_age_ms: Option<u64>) {
        if let Some(age) = max_age_ms {
            let doomed: Vec<u64> = self
                .out_chunks
                .iter()
                .filter(|chunk| self.now_ms.saturating_sub(chunk.ts_ms) > age)
                .map(|chunk| chunk.chunk_no)
                .collect();
            for no in doomed {
                self.drop_out_chunk(no);
            }
        }
        while self
            .out_chunks
            .iter()
            .map(|chunk| chunk.raw_len)
            .sum::<u64>()
            > max_bytes
        {
            let Some(no) = self
                .out_chunks
                .iter()
                .min_by_key(|chunk| chunk.raw_off)
                .map(|chunk| chunk.chunk_no)
            else {
                break;
            };
            self.drop_out_chunk(no);
        }
    }

    fn drop_out_chunk(&mut self, no: u64) {
        let Some(pos) = self
            .out_chunks
            .iter()
            .position(|chunk| chunk.chunk_no == no)
        else {
            return;
        };
        let chunk = self.out_chunks.remove(pos);
        let _ = fs::remove_file(self.chunk_path(Stream::Out, no));
        let end = chunk.raw_off + chunk.raw_len;
        self.write_record(json!({
            "t": "drop",
            "stream": "pty_out",
            "no": no,
            "raw_off": chunk.raw_off,
            "raw_len": chunk.raw_len
        }));
        self.clear_overlapping(chunk.raw_off, end);
    }

    fn clear_overlapping(&mut self, start: u64, end: u64) {
        let pinned = self.pins.clone();
        let mut cleared = Vec::new();
        for block in &mut self.blocks {
            let (Some(from), Some(to)) = (block.out_start, block.out_end) else {
                continue;
            };
            if to <= start || from >= end || pinned.contains(&block.id) {
                continue;
            }
            block.output_available = false;
            block.out_start = None;
            block.out_end = None;
            cleared.push(block.id.clone());
        }
        for id in cleared {
            self.write_record(json!({"t": "block", "id": id, "clear": true}));
        }
    }

    fn replay(&mut self) {
        let text = fs::read_to_string(self.root.join("records.jsonl")).unwrap_or_default();
        let mut facts: Vec<Fact> = Vec::new();
        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            let value: Value = serde_json::from_str(line).expect("record");
            match value.get("t").and_then(|kind| kind.as_str()) {
                Some("chunk") => {
                    let stream =
                        Stream::parse(value["stream"].as_str().unwrap_or("")).expect("stream");
                    facts.push(Fact {
                        stream,
                        no: value["no"].as_u64().unwrap_or(0),
                        raw_off: value["raw_off"].as_u64().unwrap_or(0),
                        ts: value["ts"].as_u64().unwrap_or(0),
                        dropped: false,
                        dropped_len: 0,
                    });
                }
                Some("drop") => {
                    let stream = Stream::parse(value["stream"].as_str().unwrap_or(""));
                    let no = value["no"].as_u64();
                    if let Some(fact) = facts
                        .iter_mut()
                        .find(|fact| Some(fact.stream) == stream && Some(fact.no) == no)
                    {
                        fact.dropped = true;
                        fact.dropped_len = value["raw_len"].as_u64().unwrap_or(0);
                    }
                }
                Some("block") => self.upsert_block(&value),
                Some("key") => {
                    if let (Some(key), Some(id)) = (value["key"].as_str(), value["id"].as_str()) {
                        self.keys.insert(key.to_string(), id.to_string());
                    }
                }
                Some("pin") => {
                    if let Some(id) = value["id"].as_str() {
                        self.pins.insert(id.to_string());
                    }
                }
                _ => {}
            }
        }
        self.out_next = next_no(&facts, Stream::Out);
        self.in_next = next_no(&facts, Stream::In);
        for fact in &facts {
            let len = if fact.dropped {
                fact.dropped_len
            } else {
                fs::metadata(self.chunk_path(fact.stream, fact.no))
                    .map(|meta| meta.len())
                    .unwrap_or(0)
            };
            let end = fact.raw_off + len;
            match fact.stream {
                Stream::Out => self.out_len = self.out_len.max(end),
                Stream::In => self.in_len = self.in_len.max(end),
            }
            if fact.dropped {
                continue;
            }
            let meta = ChunkMeta {
                chunk_no: fact.no,
                raw_off: fact.raw_off,
                raw_len: len,
                ts_ms: fact.ts,
            };
            match fact.stream {
                Stream::Out => self.out_chunks.push(meta),
                Stream::In => self.in_chunks.push(meta),
            }
        }
        self.next_id = self
            .blocks
            .iter()
            .filter_map(|block| block.id.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
    }

    fn upsert_block(&mut self, value: &Value) {
        let id = value["id"].as_str().unwrap_or("").to_string();
        if !self.blocks.iter().any(|block| block.id == id) {
            self.blocks.push(BlockRow {
                id: id.clone(),
                state: "running".into(),
                out_start: None,
                out_end: None,
                exit_code: None,
                output_available: true,
                via: None,
                principal: None,
                routed_by: None,
            });
        }
        let block = self
            .blocks
            .iter_mut()
            .find(|block| block.id == id)
            .expect("block");
        if let Some(state) = value["state"].as_str() {
            block.state = state.to_string();
        }
        if let Some(start) = value["out_start"].as_u64() {
            block.out_start = Some(start);
        }
        if let Some(end) = value["out_end"].as_u64() {
            block.out_end = Some(end);
        }
        if let Some(via) = value["via"].as_str() {
            block.via = Some(via.to_owned());
        }
        if let Some(principal) = value["principal"].as_str() {
            block.principal = Some(principal.to_owned());
        }
        if let Some(author) = value.get("routed_by") {
            block.routed_by = author.is_object().then(|| author.clone());
        }
        if let Some(exit) = value.get("exit") {
            block.exit_code = exit.as_i64().map(|code| code as i32);
        }
        if value["clear"].as_bool() == Some(true) {
            block.out_start = None;
            block.out_end = None;
            block.output_available = false;
        }
        if let Some(available) = value["output_available"].as_bool() {
            block.output_available = available;
        }
    }

    fn abort_live(&mut self) {
        let end = self.out_len;
        let live: Vec<String> = self
            .blocks
            .iter()
            .filter(|block| matches!(block.state.as_str(), "prompt" | "input" | "running"))
            .map(|block| block.id.clone())
            .collect();
        for id in live {
            let out_end = {
                let block = self
                    .blocks
                    .iter_mut()
                    .find(|block| block.id == id)
                    .expect("block");
                block.state = "aborted".into();
                if block.out_end.is_none() {
                    block.out_end = Some(end);
                }
                block.out_end
            };
            self.write_record(json!({
                "t": "block",
                "id": id,
                "state": "aborted",
                "out_end": out_end
            }));
        }
    }

    fn ensure_room(&mut self, stream: Stream) {
        let needs_chunk = match self.chunks(stream).last() {
            None => true,
            Some(chunk) => chunk.raw_len >= self.chunk_size,
        };
        if needs_chunk {
            self.new_chunk(stream);
        }
    }

    fn new_chunk(&mut self, stream: Stream) {
        let (no, raw_off) = match stream {
            Stream::Out => (self.out_next, self.out_len),
            Stream::In => (self.in_next, self.in_len),
        };
        match stream {
            Stream::Out => self.out_next += 1,
            Stream::In => self.in_next += 1,
        }
        self.write_record(json!({
            "t": "chunk",
            "stream": stream.tag(),
            "no": no,
            "raw_off": raw_off,
            "ts": self.now_ms
        }));
        let path = self.chunk_path(stream, no);
        fs::create_dir_all(path.parent().expect("parent")).expect("chunk dir");
        File::create(&path).expect("chunk file");
        let meta = ChunkMeta {
            chunk_no: no,
            raw_off,
            raw_len: 0,
            ts_ms: self.now_ms,
        };
        match stream {
            Stream::Out => self.out_chunks.push(meta),
            Stream::In => self.in_chunks.push(meta),
        }
    }

    fn write_at_end(&mut self, stream: Stream, bytes: &[u8]) {
        let no = self.last(stream).chunk_no;
        let slot = match stream {
            Stream::Out => 0,
            Stream::In => 1,
        };
        if self.tails[slot]
            .as_ref()
            .is_none_or(|(open, _)| *open != no)
        {
            let file = OpenOptions::new()
                .append(true)
                .open(self.chunk_path(stream, no))
                .expect("append");
            self.tails[slot] = Some((no, file));
        }
        let (_, file) = self.tails[slot].as_mut().expect("tail");
        file.write_all(bytes).expect("write");
        let chunk = self.last_mut(stream);
        chunk.raw_len += bytes.len() as u64;
        match stream {
            Stream::Out => self.out_len += bytes.len() as u64,
            Stream::In => self.in_len += bytes.len() as u64,
        }
    }

    fn last(&self, stream: Stream) -> &ChunkMeta {
        self.chunks(stream).last().expect("chunk")
    }

    fn last_mut(&mut self, stream: Stream) -> &mut ChunkMeta {
        match stream {
            Stream::Out => self.out_chunks.last_mut().expect("chunk"),
            Stream::In => self.in_chunks.last_mut().expect("chunk"),
        }
    }

    fn chunk_path(&self, stream: Stream, no: u64) -> PathBuf {
        self.root.join(stream.tag()).join(format!("{no:06}"))
    }

    fn covers(&self, start: u64, end: u64) -> bool {
        if start >= end {
            return true;
        }
        let mut at = start;
        let mut chunks: Vec<&ChunkMeta> = self.out_chunks.iter().collect();
        chunks.sort_by_key(|chunk| chunk.raw_off);
        for chunk in chunks {
            let from = chunk.raw_off;
            let to = from + chunk.raw_len;
            if to <= at {
                continue;
            }
            if from > at {
                return false;
            }
            at = to;
            if at >= end {
                return true;
            }
        }
        false
    }

    /// Marks `pty_in` bytes at `off` as the terminal's own replies, not typed input (M33).
    pub fn note_terminal(&self, pane: &str, off: u64, len: usize) {
        self.write_record(
            json!({"t": "terminal", "stream": "pty_in", "pane": pane, "off": off, "len": len}),
        );
    }

    /// Marks that `pty_in` skipped input to a pane with echo off. Replay ignores it.
    pub fn note_redacted(&self, pane: &str) {
        self.write_record(json!({"t": "redacted", "stream": "pty_in", "pane": pane}));
    }

    /// Marks `pty_in` bytes as a chat message typed into the pane (M65).
    pub fn note_chat(&self, pane: &str, off: u64, len: usize) {
        self.write_record(
            json!({"t": "chat", "stream": "pty_in", "pane": pane, "off": off, "len": len}),
        );
    }

    fn write_record(&self, value: Value) {
        let mut records = self.records.borrow_mut();
        let file = records.get_or_insert_with(|| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.root.join("records.jsonl"))
                .expect("records")
        });
        // One write per record, so a reader never sees half a line.
        file.write_all(format!("{value}\n").as_bytes())
            .expect("record");
    }
}

fn next_no(facts: &[Fact], stream: Stream) -> u64 {
    facts
        .iter()
        .filter(|fact| fact.stream == stream)
        .map(|fact| fact.no + 1)
        .max()
        .unwrap_or(0)
}
