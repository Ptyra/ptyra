//! Shell-integration state. Markers are OSC 133 and OSC 633. Bytes with no
//! marker do not create blocks.

use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

#[derive(Clone, Default)]
pub(crate) struct BlockIds(Arc<AtomicU64>);

impl BlockIds {
    pub(crate) fn resume_after(&self, id: u64) {
        self.0.fetch_max(id, Ordering::Relaxed);
    }

    fn mint(&self) -> String {
        (self.0.fetch_add(1, Ordering::Relaxed) + 1).to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub id: String,
    pub parent_id: Option<String>,
    pub state: &'static str,
    pub exit_code: Option<i32>,
    pub host: Option<String>,
    pub cwd: Option<String>,
    pub routed_by: Option<serde_json::Value>,
    pub command_typed: Option<String>,
    pub command_reported: Option<String>,
    pub report_verified: bool,
    pub fullscreen: bool,
    pub snapshot_ref: Option<String>,
    pub via: Option<String>,
    pub principal: Option<String>,
    pub agent_text: Option<String>,
    pub opened_ms: Option<u64>,
    started_ms: Option<u64>,
    pub closed_ms: Option<u64>,
    pub meta: Option<String>,
    typed_closed: bool,
    from_submit: bool,
    out_start: Option<usize>,
    /// Where `C` ended: the first byte of the command's own output.
    ran_at: Option<usize>,
    out_end: Option<usize>,
}

impl Block {
    /// At a prompt and not yet submitted: the prompt editor may hold keys.
    /// After Enter, keys before 133;C are type-ahead for the command.
    pub(crate) fn takes_edits(&self) -> bool {
        matches!(self.state, "prompt" | "input") && !self.from_submit
    }

    pub(crate) fn duration_ms(&self, now: Option<u64>) -> Option<u64> {
        let end = self.closed_ms.or(now)?;
        Some(end.saturating_sub(self.started_ms?))
    }

    /// Where this block's prompt began in the pane's output (M34 prompt jumps).
    pub fn prompt_offset(&self) -> Option<usize> {
        self.out_start
    }
}

/// The newest bytes of a stream, by their offset in the whole stream.
#[derive(Default)]
pub(crate) struct Tail {
    start: usize,
    bytes: Vec<u8>,
}

impl Tail {
    /// At least this much of the end is kept, and at most twice this is held.
    pub(crate) const KEEP: usize = 4 * 1024 * 1024;

    pub(crate) fn push(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
        if self.bytes.len() > 2 * Self::KEEP {
            let drop = self.bytes.len() - Self::KEEP;
            self.bytes.drain(..drop);
            self.start += drop;
        }
    }

    pub(crate) fn start(&self) -> usize {
        self.start
    }

    pub(crate) fn end(&self) -> usize {
        self.start + self.bytes.len()
    }

    /// The bytes kept between two offsets, and the offset of the first one.
    pub(crate) fn slice(&self, from: usize, to: usize) -> (usize, &[u8]) {
        let from = from.clamp(self.start, self.end());
        let to = to.clamp(from, self.end());
        (from, &self.bytes[from - self.start..to - self.start])
    }
}

pub struct Machine {
    buf: Vec<u8>,
    blocks: Vec<Block>,
    first_dirty: usize,
    host: Option<String>,
    cwd: Option<String>,
    ids: BlockIds,
    pane_log: Tail,
    nonce: Option<String>,
    /// The last `A` offered `click_events=1`: a click at the prompt may move the cursor.
    click_events: bool,
    now_ms: Option<u64>,
    prompts: u64,
}

impl Default for Machine {
    fn default() -> Self {
        Self::new()
    }
}

impl Machine {
    pub fn new() -> Self {
        Self::with_ids(BlockIds::default())
    }

    pub(crate) fn with_ids(ids: BlockIds) -> Self {
        Self {
            buf: Vec::new(),
            blocks: Vec::new(),
            first_dirty: 0,
            host: None,
            cwd: None,
            ids,
            pane_log: Tail::default(),
            nonce: None,
            click_events: false,
            now_ms: None,
            prompts: 0,
        }
    }

    /// How many `133;A` / `633;A` markers this machine has seen.
    pub(crate) fn prompts(&self) -> u64 {
        self.prompts
    }

    pub fn set_now(&mut self, ms: u64) {
        self.now_ms = Some(ms);
    }

    /// The directory from the last OSC 7.
    pub fn cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }

    /// The host from the last OSC 7.
    pub fn host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    pub fn click_events(&self) -> bool {
        self.click_events
    }

    pub fn set_nonce(&mut self, nonce: &str) {
        self.nonce = Some(nonce.to_string());
    }

    pub(crate) fn pane_log(&self) -> &Tail {
        &self.pane_log
    }

    /// The offset just after the marker being dispatched: `buf` holds what follows it.
    fn marker_end(&self) -> usize {
        self.pane_log.end() - self.buf.len()
    }

    /// Where the newest command's own output begins, after its echoed command line.
    pub(crate) fn command_output(&self) -> usize {
        self.blocks
            .iter()
            .rev()
            .find_map(|block| block.ran_at)
            .unwrap_or(0)
    }

    /// Bytes from the block's start through D, without any the pane no longer keeps.
    pub fn output(&self, id: &str) -> Option<Vec<u8>> {
        let block = self.blocks.iter().find(|block| block.id == id)?;
        let start = block.out_start?;
        let end = block.out_end.unwrap_or(self.pane_log.end());
        Some(self.pane_log.slice(start, end).1.to_vec())
    }

    /// Prompt, input, and running blocks end. Finished blocks stay finished.
    pub fn abort_live(&mut self) {
        for (i, block) in self.blocks.iter_mut().enumerate() {
            if matches!(block.state, "prompt" | "input" | "running") {
                block.state = "aborted";
                self.first_dirty = self.first_dirty.min(i);
            }
        }
    }

    /// A note can land only after the block has finished or been aborted.
    pub fn enrich(&mut self, id: &str, note: &str) -> bool {
        let Some(block) = self.blocks.iter_mut().find(|block| block.id == id) else {
            return false;
        };
        if !matches!(block.state, "finished" | "aborted") {
            return false;
        }
        block.meta = Some(note.to_string());
        true
    }

    pub fn meta(&self, id: &str) -> Option<&str> {
        self.blocks
            .iter()
            .find(|block| block.id == id)
            .and_then(|block| block.meta.as_deref())
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// Appends fall after the cursor. Edits move it back to the affected block.
    pub(crate) fn take_dirty_blocks(&mut self) -> &[Block] {
        let start = self.first_dirty;
        self.first_dirty = self.blocks.len();
        &self.blocks[start..]
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.pane_log.push(bytes);
        self.buf.extend_from_slice(bytes);
        loop {
            let Some(start) = self.buf.windows(2).position(|pair| pair == [0x1b, b']']) else {
                if self.buf.last() == Some(&0x1b) {
                    self.buf.clear();
                    self.buf.push(0x1b);
                } else {
                    self.buf.clear();
                }
                break;
            };
            if start > 0 {
                self.buf.drain(..start);
            }
            match osc_end(&self.buf[2..]) {
                Some(Ok((end, terminator))) => {
                    let params = String::from_utf8_lossy(&self.buf[2..2 + end]).into_owned();
                    self.buf.drain(..2 + end + terminator);
                    self.dispatch(&params);
                }
                // An ESC that is not ST ends a malformed OSC. Rescan from that ESC.
                Some(Err(at)) => {
                    self.buf.drain(..2 + at);
                }
                None => break,
            }
        }
    }

    fn dispatch(&mut self, params: &str) {
        let parts: Vec<&str> = params.split(';').collect();
        match parts.as_slice() {
            // `A` may carry options, such as `click_events=1` and `redraw=last` (M34).
            ["133" | "633", "A", options @ ..] => {
                self.click_events = options.contains(&"click_events=1");
                self.prompts = self.prompts.saturating_add(1);
                self.on_a();
            }
            ["133" | "633", "B"] => self.on_b(),
            ["133" | "633", "C"] => self.on_c(),
            ["133" | "633", "D"] => self.on_d(None),
            ["133" | "633", "D", code, ..] => self.on_d(code.parse().ok()),
            ["633", "E", cmd] => self.on_e(&unescape(cmd), None),
            ["633", "E", cmd, nonce] => self.on_e(&unescape(cmd), Some(nonce)),
            ["7", url] => self.apply_location(url),
            _ => {}
        }
    }

    fn on_a(&mut self) {
        let live = self
            .live()
            .map(|block| (block.state, block.host.clone(), block.id.clone()));
        match live {
            None | Some(("finished", _, _)) | Some(("aborted", _, _)) => self.open(None),
            Some(("running", host, parent)) if host != self.host => self.open(Some(parent)),
            Some(_) => {}
        }
    }

    fn on_b(&mut self) {
        if let Some(block) = self.live_mut() {
            if matches!(block.state, "prompt" | "input") {
                block.state = "input";
            }
        }
    }

    fn on_c(&mut self) {
        let now = self.now_ms;
        let at = self.marker_end();
        if let Some(block) = self.live_mut() {
            if block.state == "input" {
                block.started_ms = now;
                block.state = "running";
                block.ran_at = Some(at);
                block.typed_closed = true;
            }
        }
    }

    fn on_d(&mut self, exit_code: Option<i32>) {
        let end = self.marker_end();
        let now = self.now_ms;
        if let Some(block) = self.live_mut() {
            if matches!(block.state, "input" | "running") {
                if block.state == "input" && block.command_typed.is_some() {
                    block.started_ms = now;
                }
                block.state = "finished";
                block.exit_code = exit_code;
                block.closed_ms = now;
                if block.out_end.is_none() {
                    block.out_end = Some(end);
                }
            }
        }
    }

    fn on_e(&mut self, cmd: &str, nonce: Option<&str>) {
        let verified = match (nonce, self.nonce.as_deref()) {
            (Some(got), Some(expect)) => got == expect,
            _ => false,
        };
        if let Some(block) = self.live_mut() {
            block.command_reported = Some(cmd.to_string());
            block.report_verified = verified;
        }
    }

    fn open(&mut self, parent_id: Option<String>) {
        self.blocks.push(Block {
            id: self.ids.mint(),
            parent_id,
            state: "prompt",
            exit_code: None,
            host: self.host.clone(),
            cwd: self.cwd.clone(),
            command_typed: None,
            routed_by: None,
            command_reported: None,
            report_verified: false,
            fullscreen: false,
            snapshot_ref: None,
            via: None,
            principal: None,
            agent_text: None,
            opened_ms: self.now_ms,
            started_ms: None,
            closed_ms: None,
            meta: None,
            typed_closed: false,
            from_submit: false,
            out_start: Some(self.pane_log.end()),
            ran_at: None,
            out_end: None,
        });
    }

    /// Records the command Submit wrote. Returns false once `C` has closed it
    /// or when no prompt is open, and does not change the block in that case.
    pub fn set_command_typed(&mut self, text: &str) -> bool {
        self.set_submitted(text, "client", "native")
    }

    pub fn set_submitted(&mut self, text: &str, via: &str, principal: &str) -> bool {
        let Some(block) = self.live_mut() else {
            return false;
        };
        if block.typed_closed || !matches!(block.state, "prompt" | "input") {
            return false;
        }
        if let (Some(command), false) = (&mut block.command_typed, block.from_submit) {
            if !command.is_empty()
                && (block.via.as_deref() != Some(via)
                    || block.principal.as_deref() != Some(principal))
            {
                block.routed_by =
                    Some(serde_json::json!({"via":block.via,"principal":block.principal}));
            }
            command.push_str(text);
            command.truncate(command.trim_end_matches(['\r', '\n']).len());
        } else {
            block.command_typed = Some(text.trim_end_matches(['\r', '\n']).to_string());
        }
        block.from_submit = true;
        block.via = Some(via.to_string());
        block.principal = Some(principal.to_string());
        true
    }

    pub(crate) fn route_answer(&mut self, keys: &str, via: &str, principal: &str) {
        let Some(block) = self.live_mut() else { return };
        if block.typed_closed || block.from_submit || !matches!(block.state, "prompt" | "input") {
            return;
        }
        let command = keys.split(['\r', '\n']).next().unwrap();
        block
            .command_typed
            .get_or_insert_default()
            .push_str(command);
        block.typed_closed = command.len() < keys.len();
        block.via = Some(via.to_string());
        block.principal = Some(principal.to_string());
    }

    /// Keystrokes the server sent to the shell between B and C.
    pub fn route_keys(&mut self, text: &str) {
        self.route_client_keys(text, "native");
    }

    pub(crate) fn route_client_keys(&mut self, text: &str, principal: &str) {
        let Some(block) = self.live_mut() else {
            return;
        };
        if block.typed_closed || block.from_submit || block.state != "input" {
            return;
        }
        if let Some(existing) = block.command_typed.as_mut() {
            existing.push_str(text);
        } else {
            block.command_typed = Some(text.to_string());
        }
        if block.via.is_none() {
            block.via = Some("client".to_string());
            block.principal = Some(principal.to_string());
        }
    }

    /// Alternate screen while a command is running. Does not decode the grid.
    pub fn note_fullscreen(&mut self) {
        if let Some(block) = self.live_mut() {
            if block.state == "running" {
                block.fullscreen = true;
            }
        }
    }

    /// Text the agent client recorded. The pane bytes are not read.
    pub fn record_agent(&mut self, text: &str, principal: &str) -> String {
        let id = self.ids.mint();
        self.blocks.push(Block {
            id: id.clone(),
            parent_id: None,
            state: "finished",
            exit_code: None,
            host: self.host.clone(),
            cwd: self.cwd.clone(),
            command_typed: None,
            routed_by: None,
            command_reported: None,
            report_verified: false,
            fullscreen: false,
            snapshot_ref: None,
            via: Some("api".to_string()),
            principal: Some(principal.to_string()),
            agent_text: Some(text.to_string()),
            opened_ms: self.now_ms,
            started_ms: None,
            closed_ms: self.now_ms,
            meta: None,
            typed_closed: true,
            from_submit: false,
            out_start: None,
            ran_at: None,
            out_end: None,
        });
        id
    }

    fn live(&self) -> Option<&Block> {
        self.blocks
            .last()
            .filter(|block| matches!(block.state, "prompt" | "input" | "running"))
    }

    fn live_mut(&mut self) -> Option<&mut Block> {
        self.live()?;
        self.first_dirty = self.first_dirty.min(self.blocks.len() - 1);
        self.blocks.last_mut()
    }
}

impl Machine {
    fn apply_location(&mut self, url: &str) {
        self.host = host_of(url);
        self.cwd = cwd_of(url);
        if let Some(cwd) = self.cwd.clone() {
            if let Some(block) = self.live_mut() {
                block.cwd = Some(cwd);
            }
        }
    }
}

fn cwd_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let index = rest.find('/')?;
    let path = &rest[index..];
    if path.is_empty() {
        None
    } else {
        Some(path.to_string())
    }
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

/// Where an OSC body ends: `Ok((len, terminator len))` at the first BEL or ST,
/// `Err(at)` at an ESC that is not ST, or `None` while the body is incomplete.
pub(crate) fn osc_end(body: &[u8]) -> Option<Result<(usize, usize), usize>> {
    let at = body
        .iter()
        .position(|byte| *byte == 0x07 || *byte == 0x1b)?;
    if body[at] == 0x07 {
        return Some(Ok((at, 1)));
    }
    match body.get(at + 1) {
        Some(b'\\') => Some(Ok((at, 2))),
        Some(_) => Some(Err(at)),
        None => None,
    }
}

/// Decodes a `633;E` command line: `\\` is a backslash and `\xNN` is that byte.
fn unescape(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'\\' {
            if bytes.get(at + 1) == Some(&b'\\') {
                out.push(b'\\');
                at += 2;
                continue;
            }
            if bytes.get(at + 1) == Some(&b'x') {
                let hex = text
                    .get(at + 2..at + 4)
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok());
                if let Some(byte) = hex {
                    out.push(byte);
                    at += 4;
                    continue;
                }
            }
        }
        out.push(bytes[at]);
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn submit_keeps_routed_text_and_credits_enter() {
    for (via, principal, expected) in [
        ("client", "native", false),
        ("api", "native", true),
        ("client", "other", true),
    ] {
        let mut machine = Machine::new();
        machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
        machine.route_answer("echo ", via, principal);
        assert!(machine.set_submitted("hi\r", "client", "native"));
        let block = &machine.blocks()[0];
        assert_eq!(block.command_typed.as_deref(), Some("echo hi"));
        assert_eq!(
            block.routed_by,
            expected.then(|| serde_json::json!({"via":via,"principal":principal}))
        );
        assert_eq!(block.via.as_deref(), Some("client"));
        assert_eq!(block.principal.as_deref(), Some("native"));
    }
}
