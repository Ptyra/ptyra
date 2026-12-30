//! The line the live terminal is editing, and the status row under the grid.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::blocks::{Block, BlockIds, Machine};
use crate::gate::{Gate, Kind};

const NATIVE: &str = "native";
const API: &str = "api";
/// The most output one block read or one wait pass decodes. More would stall the main loop.
const READ_CAP: usize = 256 * 1024;

/// How many commands the screen keeps above the status line.
pub const HISTORY_ROWS: usize = 3;

struct Ask {
    id: String,
    prompt: String,
    open: bool,
    cancelled: bool,
    answer: Option<String>,
    occupant: Option<String>,
    /// Declared `(label, keys)`. Answering with a label writes its keys into this pane (M28).
    choices: Vec<(String, String)>,
}

struct Occupant {
    name: String,
    reported: String,
    reported_once: bool,
    child: Child,
}

#[derive(Debug)]
pub enum Wait {
    Ready(String),
    Pending(PendingWait),
}

#[derive(Debug)]
pub struct PendingWait {
    id: Value,
    kind: WaitKind,
    timeout: u64,
    report_block: bool,
    pub(crate) pane: String,
}

#[derive(Debug)]
enum WaitKind {
    Prompt,
    Block(String),
    Exit,
    Idle(u64),
    /// The pattern, and the output offset still to be read.
    Regex(String, Cell<usize>),
    Occupant(String),
}

impl PendingWait {
    pub fn timeout_ms(&self) -> u64 {
        self.timeout
    }

    pub fn timed_out(&self) -> String {
        rpc_error(&self.id, "Timeout")
    }
}

pub struct Live {
    machine: Machine,
    pending: String,
    asks: Vec<Ask>,
    next_ask: u64,
    pub(crate) resume: Option<String>,
    resume_id: Option<String>,
    screen: String,
    occupants: Vec<Occupant>,
    gate: Gate,
    integration: bool,
    keys: HashMap<String, String>,
    staged: Vec<u8>,
    last_output: Option<Instant>,
    acks: HashSet<String>,
    closed: bool,
    account: Option<String>,
    report_token: Option<String>,
    agent: Option<(String, String)>,
    pub(crate) reply: Option<String>,
    prompts: u64,
    /// A view has typed since the last Enter (M65).
    typed: bool,
    /// The last message sent in this pane came from chat.
    from_chat: bool,
    /// The last key was a backslash, which turns Enter into a new line.
    backslash: bool,
}

impl Default for Live {
    fn default() -> Self {
        Self::new()
    }
}

impl Live {
    pub fn new() -> Self {
        Self::with_ids(BlockIds::default())
    }

    pub(crate) fn with_ids(ids: BlockIds) -> Self {
        Self {
            machine: Machine::with_ids(ids),
            pending: String::new(),
            asks: Vec::new(),
            next_ask: 1,
            resume: None,
            resume_id: None,
            screen: String::new(),
            occupants: Vec::new(),
            gate: native_gate(),
            integration: true,
            keys: HashMap::new(),
            staged: Vec::new(),
            last_output: None,
            acks: HashSet::new(),
            closed: false,
            account: None,
            report_token: None,
            agent: None,
            reply: None,
            prompts: 0,
            typed: false,
            from_chat: false,
            backslash: false,
        }
    }

    /// Where each block's prompt began in this pane's output, oldest first.
    pub(crate) fn prompt_offsets(&self) -> Vec<u64> {
        self.machine
            .blocks()
            .iter()
            .filter_map(Block::prompt_offset)
            .filter_map(|offset| u64::try_from(offset).ok())
            .collect()
    }

    /// The shell's last `133;A` offered `click_events=1` (M34).
    pub(crate) fn click_events(&self) -> bool {
        self.machine.click_events()
    }

    /// The pane's last OSC 7 directory (M34).
    pub(crate) fn cwd(&self) -> Option<String> {
        self.machine.cwd().map(str::to_string)
    }

    /// The pane's last OSC 7 host (M42).
    pub(crate) fn host(&self) -> Option<String> {
        self.machine.host().map(str::to_string)
    }

    /// The nonce this pane's shell was started with. A `633;E` that carries it is verified.
    pub(crate) fn set_nonce(&mut self, nonce: &str) {
        self.machine.set_nonce(nonce);
    }

    pub(crate) fn set_report_token(&mut self, token: &str) {
        self.report_token = Some(token.to_string());
        self.agent = None;
        self.reply = None;
    }

    pub(crate) fn hold_reply(&mut self, text: &str) {
        if !text.is_empty() {
            self.reply =
                (!self.closed && text.chars().count() <= 200_000).then(|| text.to_string());
        }
    }

    pub(crate) fn report_token(&self) -> Option<&str> {
        self.report_token.as_deref()
    }

    pub(crate) fn agent_json(&self) -> Value {
        match &self.agent {
            Some((name, state)) => json!({"name": name, "state": state}),
            None => Value::Null,
        }
    }

    pub(crate) fn agent_pair(&self) -> Option<(String, String)> {
        self.agent.clone()
    }

    pub(crate) fn command_running(&self) -> bool {
        self.machine
            .blocks()
            .last()
            .is_some_and(|block| block.state == "running")
    }

    pub(crate) fn lease_held(&self) -> bool {
        self.gate.lease().is_some()
    }

    pub(crate) fn asking(&self) -> bool {
        self.ask_is_open()
    }

    pub(crate) fn last_from_chat(&self) -> bool {
        self.from_chat && self.agent.is_some()
    }

    pub(crate) fn note_chat(&mut self) {
        self.from_chat = true;
    }

    pub(crate) fn typed(&self) -> bool {
        self.typed
    }

    /// A view key or paste that wrote. Enter clears the hold. Answers to a blocked agent,
    /// Escape, Tab, Shift+Tab, and paging do not set it. Up and Down do, and so do the keys
    /// that only add a line: Option+Enter, Ctrl+J, and a backslash before Enter.
    pub(crate) fn note_view_input(&mut self, keys: &str, paste: bool, blocked: bool) {
        let enter = keys == "\x1b[13u" || (keys.ends_with('\r') && !keys.ends_with("\x1b\r"));
        let line = std::mem::replace(&mut self.backslash, keys.ends_with('\\'));
        if !paste && enter && !line && !keys.ends_with("\\\r") {
            self.typed = false;
            self.from_chat = false;
        } else if !blocked && (paste || !ignores_typing(keys)) {
            self.typed = true;
        }
    }

    /// The agent's question was answered, so its state is unknown until it reports again.
    pub(crate) fn unblock_agent(&mut self) {
        if let Some((_, state)) = self.agent.as_mut().filter(|(_, state)| state == "blocked") {
            *state = "unknown".to_string();
        }
    }

    /// Applies one OSC 7701 body. Returns the event body when `agent` changed.
    pub(crate) fn apply_report(&mut self, body: &[u8]) -> Option<String> {
        let (token, name, state) = crate::report::parse(body)?;
        if self.report_token.as_deref() != Some(token) {
            return None;
        }
        if !valid_name(name) || !crate::report::valid_state(state) {
            return None;
        }
        let next = if state == "clear" {
            None
        } else {
            Some((name.to_string(), state.to_string()))
        };
        if next.is_none() {
            self.reply = None;
        }
        self.agent = next;
        Some(name.to_owned())
    }

    pub(crate) fn set_account(&mut self, account: &str) {
        self.account = Some(account.to_string());
    }

    /// The pane's process exited (a shell exit or an ssh drop). Its live block aborts.
    pub fn process_exited(&mut self) {
        self.machine.abort_live();
        self.agent = None;
        self.reply = None;
        self.typed = false;
    }

    /// The pane is gone. Live blocks abort, asks cancel, and the occupant is cleared.
    pub fn close_pane(&mut self) {
        self.closed = true;
        self.machine.abort_live();
        for ask in &mut self.asks {
            if ask.open {
                ask.open = false;
                ask.cancelled = true;
            }
        }
        for mut occupant in self.occupants.drain(..) {
            let _ = occupant.child.kill();
            let _ = occupant.child.wait();
        }
        self.pending.clear();
        self.agent = None;
        self.reply = None;
        self.typed = false;
    }

    pub fn drop_client(&mut self) {
        self.gate.disconnect(NATIVE);
    }

    pub fn take_staged(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.staged)
    }

    /// Test hook: pretend the output log has been quiet for this long.
    pub fn quiet_for(&mut self, age: Duration) {
        self.last_output = Instant::now().checked_sub(age);
    }

    pub fn set_integration(&mut self, on: bool) {
        self.integration = on;
    }

    pub fn note_fullscreen(&mut self, alt: bool) {
        if alt {
            self.machine.note_fullscreen();
        }
    }

    pub fn note_screen(&mut self, text: &str) {
        self.screen.clear();
        self.screen.push_str(text);
    }

    pub fn screen(&self) -> &str {
        &self.screen
    }

    /// Feeds shell output. Returns keys the editor still held when the shell
    /// left the prompt: they are type-ahead for the command, as in any terminal,
    /// and the caller writes them to the PTY.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        if !bytes.is_empty() {
            self.last_output = Some(Instant::now());
        }
        self.refresh_clock();
        self.machine.feed(bytes);
        if self.machine.prompts() != self.prompts {
            self.prompts = self.machine.prompts();
            self.agent = None;
            self.reply = None;
        }
        let editing = self
            .machine
            .blocks()
            .last()
            .is_some_and(|block| block.takes_edits());
        if editing {
            return Vec::new();
        }
        std::mem::take(&mut self.pending).into_bytes()
    }

    /// A feed can edit only the last block and append any number of new ones.
    pub(crate) fn feed_changes(&mut self, bytes: &[u8]) -> (Vec<Value>, Vec<u8>) {
        let blocks = self.machine.blocks();
        let start = blocks.len().saturating_sub(1);
        let before = blocks.last().cloned();
        let typed = self.feed(bytes);
        let changes = self.machine.blocks()[start..]
            .iter()
            .filter(|block| Some(*block) != before.as_ref())
            .map(block_json)
            .collect();
        (changes, typed)
    }

    pub(crate) fn take_dirty_blocks(&mut self) -> Vec<Value> {
        self.machine
            .take_dirty_blocks()
            .iter()
            .map(block_json)
            .collect()
    }

    fn refresh_clock(&mut self) {
        self.machine.set_now(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
        );
    }

    pub fn pending(&self) -> &str {
        &self.pending
    }

    /// The newest blocks, oldest first. Each line is `id  command  exit N`.
    pub fn history(&self, limit: usize) -> Vec<String> {
        let blocks = self.machine.blocks();
        let skip = blocks.len().saturating_sub(limit);
        blocks.iter().skip(skip).map(history_line).collect()
    }

    /// Grid rows and history rows for a terminal of `rows`. The last row is status.
    pub fn layout(rows: u16) -> (u16, u16) {
        if rows <= 2 {
            return (rows.max(1), 0);
        }
        let history = u16::try_from(HISTORY_ROWS).unwrap_or(3).min(rows - 2);
        (rows - 1 - history, history)
    }

    pub fn editor_open(&self, alt: bool, mouse: bool) -> bool {
        let at_prompt = self
            .machine
            .blocks()
            .last()
            .is_some_and(|block| block.takes_edits());
        at_prompt && !alt && !mouse
    }

    /// Bytes that should be written to the pty. An empty vec means the key
    /// stayed in the editor.
    pub fn handle_key(&mut self, mut text: &str, alt: bool, mouse: bool) -> Vec<u8> {
        self.cancel_resume(text);
        self.refresh_clock();
        if !self.editor_open(alt, mouse) {
            return self.key(text, alt, mouse);
        }
        let mut bytes = Vec::new();
        while !text.is_empty() {
            let n = if text.starts_with('\x1b') {
                let prefix = if text.starts_with("\x1b[") || text.starts_with("\x1bO") {
                    2
                } else {
                    1
                };
                text[prefix..]
                    .char_indices()
                    .find(|(_, c)| prefix == 1 || ('@'..='~').contains(c))
                    .map_or(text.len(), |(i, c)| prefix + i + c.len_utf8())
            } else {
                match text.find(|c: char| c.is_ascii_control() || !c.is_ascii()) {
                    Some(0) => text.chars().next().unwrap().len_utf8(),
                    Some(n) => n,
                    None => text.len(),
                }
            };
            bytes.extend(self.key(&text[..n], alt, mouse));
            text = &text[n..];
        }
        bytes
    }

    /// The human may write to the program now: no other client holds the lease.
    pub(crate) fn can_write(&self) -> bool {
        self.gate.can_write(NATIVE)
    }

    pub(crate) fn set_bracketed(&mut self, on: bool) {
        self.gate.set_bracketed(on);
    }

    pub(crate) fn paste(&mut self, text: &str, alt: bool, mouse: bool) -> Vec<u8> {
        self.cancel_resume(text);
        if self.ask_is_open() && self.editor_open(alt, mouse) {
            return Vec::new();
        }
        let Ok(bytes) = self.gate.paste(NATIVE, text) else {
            return Vec::new();
        };
        if !self.editor_open(alt, mouse) {
            return bytes;
        }
        let mut line = std::mem::take(&mut self.pending);
        let principal = self.account.as_deref().unwrap_or(NATIVE);
        self.machine.route_client_keys(&line, principal);
        self.machine.route_client_keys(text, principal);
        line.reserve(bytes.len());
        let mut out = line.into_bytes();
        out.extend(bytes);
        out
    }

    fn key(&mut self, text: &str, alt: bool, mouse: bool) -> Vec<u8> {
        if self.ask_is_open() && self.editor_open(alt, mouse) {
            return Vec::new();
        }
        if !self.editor_open(alt, mouse) {
            if !self.gate.can_write(NATIVE) {
                return Vec::new();
            }
            return text.as_bytes().to_vec();
        }
        if text == "\r" || text == "\n" {
            if !self.gate.can_write(NATIVE) {
                return Vec::new();
            }
            let mut line = std::mem::take(&mut self.pending);
            let principal = self.account.clone().unwrap_or_else(|| NATIVE.to_string());
            let _ = self.machine.set_submitted(&line, "client", &principal);
            line.push('\n');
            return line.into_bytes();
        }
        if text == "\u{7f}" || text == "\u{8}" {
            // Paste already sent the text to the shell. Let its editor erase it.
            if self.pending.pop().is_none() && self.gate.can_write(NATIVE) {
                return text.as_bytes().to_vec();
            }
            return Vec::new();
        }
        if editable(text) {
            self.pending.push_str(text);
            return Vec::new();
        }
        if !self.gate.can_write(NATIVE) {
            return Vec::new();
        }
        let mut out = std::mem::take(&mut self.pending).into_bytes();
        out.extend_from_slice(text.as_bytes());
        self.machine.route_client_keys(
            &String::from_utf8_lossy(&out),
            self.account.as_deref().unwrap_or(NATIVE),
        );
        out
    }

    /// `None` when this request is not a wait. Screen text does not finish a block
    /// wait. A timeout is the caller's to report, and it does not kill the command.
    pub fn start_wait(
        &mut self,
        request: &str,
        alt: bool,
        mouse: bool,
    ) -> Option<Result<Wait, String>> {
        self.refresh_clock();
        let value: Value = serde_json::from_str(request).ok()?;
        let method = value
            .get("method")
            .and_then(|method| method.as_str())
            .unwrap_or("");
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        let params = value.get("params").cloned().unwrap_or(Value::Null);
        if method == "occupant.start" {
            return Some(self.start_occupant_wait(&id, &params, alt, mouse));
        }
        if method == "block.run" && params.get("wait").and_then(|wait| wait.as_bool()) == Some(true)
        {
            return Some(self.start_run_wait(&id, &params, alt, mouse));
        }
        if method != "pane.wait_for" {
            return None;
        }
        let until = params
            .get("until")
            .and_then(|until| until.as_str())
            .unwrap_or("");
        let kind = match until {
            "prompt" => WaitKind::Prompt,
            "exit" => WaitKind::Exit,
            "idle_ms" => {
                let idle = params.get("idle_ms").and_then(|idle| idle.as_u64());
                let Some(idle) = idle else {
                    return Some(Err(rpc_error(&id, "Rejected")));
                };
                WaitKind::Idle(idle)
            }
            "regex" => {
                let pattern = params
                    .get("pattern")
                    .and_then(|pattern| pattern.as_str())
                    .unwrap_or("");
                if linear_match(pattern, "").is_err() {
                    return Some(Err(rpc_error(&id, "Rejected")));
                }
                WaitKind::Regex(
                    pattern.to_string(),
                    Cell::new(self.machine.command_output()),
                )
            }
            "block" => {
                let block_id = params
                    .get("block_id")
                    .and_then(|id| id.as_str())
                    .unwrap_or("");
                if block_id.is_empty()
                    || self
                        .machine
                        .blocks()
                        .iter()
                        .all(|block| block.id != block_id)
                {
                    return Some(Err(rpc_error(&id, "Rejected")));
                }
                WaitKind::Block(block_id.to_string())
            }
            _ => return Some(Err(rpc_error(&id, "Rejected"))),
        };
        let timeout = timeout_of(&params);
        Some(self.park(id, kind, timeout, false, alt, mouse))
    }

    pub fn poll_wait(&self, wait: &PendingWait, alt: bool, mouse: bool) -> Option<String> {
        self.wait_result(&wait.kind, alt, mouse)
            .map(|result| rpc_ok(&wait.id, result))
    }

    pub fn timeout_reply(&self, wait: &PendingWait) -> String {
        if !wait.report_block {
            return wait.timed_out();
        }
        let WaitKind::Block(id) = &wait.kind else {
            return wait.timed_out();
        };
        let Some(block) = self.machine.blocks().iter().find(|block| &block.id == id) else {
            return wait.timed_out();
        };
        rpc_ok(
            &wait.id,
            json!({"timed_out": true, "block": block_json(block)}),
        )
    }

    fn park(
        &self,
        id: Value,
        kind: WaitKind,
        timeout: u64,
        report_block: bool,
        alt: bool,
        mouse: bool,
    ) -> Result<Wait, String> {
        let pending = PendingWait {
            id: id.clone(),
            kind,
            timeout,
            report_block,
            pane: String::new(),
        };
        if let Some(result) = self.wait_result(&pending.kind, alt, mouse) {
            return Ok(Wait::Ready(rpc_ok(&id, result)));
        }
        if timeout == 0 {
            return if report_block {
                Ok(Wait::Ready(self.timeout_reply(&pending)))
            } else {
                Err(pending.timed_out())
            };
        }
        Ok(Wait::Pending(pending))
    }

    fn start_run_wait(
        &mut self,
        id: &Value,
        params: &Value,
        alt: bool,
        mouse: bool,
    ) -> Result<Wait, String> {
        let command = params
            .get("command")
            .and_then(|command| command.as_str())
            .unwrap_or("");
        let wait_for = params
            .get("wait_for")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        let key = params
            .get("idempotency_key")
            .and_then(|key| key.as_str())
            .filter(|key| !key.is_empty());
        let (result, bytes) = self.finish_run(command, alt, mouse, key, wait_for);
        self.staged = bytes;
        let block = result.map_err(|message| rpc_error(id, message))?;
        let block_id = block
            .get("id")
            .and_then(|id| id.as_str())
            .unwrap_or("")
            .to_string();
        self.park(
            id.clone(),
            WaitKind::Block(block_id),
            timeout_of(params),
            true,
            alt,
            mouse,
        )
    }

    fn start_occupant_wait(
        &mut self,
        id: &Value,
        params: &Value,
        alt: bool,
        mouse: bool,
    ) -> Result<Wait, String> {
        let name = params
            .get("name")
            .and_then(|name| name.as_str())
            .unwrap_or("");
        let command = params
            .get("command")
            .and_then(|command| command.as_str())
            .unwrap_or("");
        self.start_occupant(name, command, alt, mouse)
            .map_err(|message| rpc_error(id, message))?;
        self.park(
            id.clone(),
            WaitKind::Occupant(name.to_string()),
            timeout_of(params),
            false,
            alt,
            mouse,
        )
    }

    fn wait_result(&self, kind: &WaitKind, alt: bool, mouse: bool) -> Option<Value> {
        if self.closed {
            return Some(json!({"closed": true}));
        }
        match kind {
            WaitKind::Prompt => {
                if self.editor_open(alt, mouse) {
                    Some(json!({"until": "prompt", "ready": true}))
                } else {
                    None
                }
            }
            WaitKind::Block(id) => {
                let block = self.machine.blocks().iter().find(|block| &block.id == id)?;
                if block.state == "finished" || self.acks.contains(id) {
                    Some(json!({"until": "block", "ready": true, "block": block_json(block)}))
                } else {
                    None
                }
            }
            WaitKind::Exit => {
                let block = self.machine.blocks().last()?;
                if block.state == "finished" {
                    Some(json!({"until": "exit", "ready": true, "exit_code": block.exit_code}))
                } else {
                    None
                }
            }
            WaitKind::Idle(ms) => {
                let quiet = match self.last_output {
                    None => true,
                    Some(at) => at.elapsed() >= Duration::from_millis(*ms),
                };
                if quiet {
                    Some(json!({"until": "idle_ms", "ready": true}))
                } else {
                    None
                }
            }
            WaitKind::Regex(pattern, from) => self
                .output_matches(pattern, from)
                .then(|| json!({"until": "regex", "ready": true})),
            WaitKind::Occupant(name) => {
                let occupant = self
                    .occupants
                    .iter()
                    .find(|occupant| &occupant.name == name)?;
                if !occupant.reported_once {
                    return None;
                }
                Some(json!({
                    "until": "occupant",
                    "name": name,
                    "state": self.visible_state(name)?,
                }))
            }
        }
    }

    /// One JSON-RPC request. `block.run` returns the bytes to write. `resize`
    /// and `focus` are rejected and return no bytes.
    pub fn call(&mut self, request: &str, alt: bool, mouse: bool) -> (String, Vec<u8>) {
        self.call_from(request, alt, mouse, None)
    }

    pub(crate) fn call_from(
        &mut self,
        request: &str,
        alt: bool,
        mouse: bool,
        view: Option<&str>,
    ) -> (String, Vec<u8>) {
        self.refresh_clock();
        let value: Value = match serde_json::from_str(request) {
            Ok(value) => value,
            Err(_) => {
                return (
                    json!({
                        "jsonrpc": "2.0",
                        "id": null,
                        "error": {"code": -32700, "message": "Parse error"}
                    })
                    .to_string(),
                    Vec::new(),
                );
            }
        };
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        let method = value
            .get("method")
            .and_then(|method| method.as_str())
            .unwrap_or("");
        let params = value.get("params").cloned().unwrap_or(Value::Null);
        let command = params
            .get("command")
            .and_then(|command| command.as_str())
            .unwrap_or("");
        let (result, bytes) = match method {
            "pane.read" => match self.read_pane(&params) {
                Ok(value) => (Ok(value), Vec::new()),
                Err(message) => (Err(message), Vec::new()),
            },
            "pane.pending_input" => (Ok(json!({"pending": self.pending})), Vec::new()),
            "pane.send_keys" => {
                let keys = params
                    .get("keys")
                    .and_then(|keys| keys.as_str())
                    .unwrap_or("");
                if keys.is_empty() {
                    (Err("Rejected"), Vec::new())
                } else if self.ask_is_open()
                    || self.editor_open(alt, mouse)
                    || !self.gate.can_write(API)
                {
                    (Err("Busy"), Vec::new())
                } else {
                    (Ok(json!({"sent": true})), keys.as_bytes().to_vec())
                }
            }
            "input.acquire" => match self.gate.acquire(API) {
                Ok(()) => (Ok(json!({"lease": API})), Vec::new()),
                Err(message) => (Err(message), Vec::new()),
            },
            "input.release" => match self.gate.release(API) {
                Ok(()) => (Ok(json!({"lease": Value::Null})), Vec::new()),
                Err(message) => (Err(message), Vec::new()),
            },
            "input.paste" => {
                let text = params
                    .get("text")
                    .and_then(|text| text.as_str())
                    .unwrap_or("");
                if text.is_empty() {
                    (Err("Rejected"), Vec::new())
                } else if self.ask_is_open() || self.editor_open(alt, mouse) {
                    (Err("Busy"), Vec::new())
                } else {
                    match self.gate.paste(API, text) {
                        Ok(bytes) => (Ok(json!({"sent": true})), bytes),
                        Err(message) => (Err(message), Vec::new()),
                    }
                }
            }
            "block.run" => {
                let wait_for = params
                    .get("wait_for")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                let key = params
                    .get("idempotency_key")
                    .and_then(|key| key.as_str())
                    .filter(|key| !key.is_empty())
                    .map(str::to_string);
                if let Some(key) = key.as_deref() {
                    if let Some(id) = self.keys.get(key).cloned() {
                        let found = self
                            .machine
                            .blocks()
                            .iter()
                            .find(|block| block.id == id)
                            .map(block_json);
                        if let Some(block) = found {
                            (Ok(block), Vec::new())
                        } else {
                            (Err("Rejected"), Vec::new())
                        }
                    } else {
                        self.finish_run(command, alt, mouse, Some(key), wait_for)
                    }
                } else {
                    self.finish_run(command, alt, mouse, None, wait_for)
                }
            }
            "block.record" => {
                let text = params
                    .get("text")
                    .and_then(|text| text.as_str())
                    .unwrap_or("");
                if text.is_empty() {
                    (Err("Rejected"), Vec::new())
                } else {
                    let id = self.machine.record_agent(text, API);
                    let block = self
                        .machine
                        .blocks()
                        .iter()
                        .find(|block| block.id == id)
                        .map(block_json);
                    (Ok(block.expect("recorded")), Vec::new())
                }
            }
            "block.rerun" => {
                let block_id = params.get("id").and_then(|id| id.as_str()).unwrap_or("");
                match self.rerun(block_id, alt, mouse) {
                    Ok((block, bytes)) => (Ok(block), bytes),
                    Err(message) => (Err(message), Vec::new()),
                }
            }
            "block.list" => match self.listed(
                since_of(&params),
                params.get("filter").and_then(|filter| filter.as_str()),
            ) {
                Ok(blocks) => (Ok(Value::Array(blocks)), Vec::new()),
                Err(message) => (Err(message), Vec::new()),
            },
            "block.get" => match self.block_get(&params) {
                Ok(block) => (Ok(block), Vec::new()),
                Err(message) => (Err(message), Vec::new()),
            },
            "block.ack" => {
                let block_id = params.get("id").and_then(|id| id.as_str()).unwrap_or("");
                if self
                    .machine
                    .blocks()
                    .iter()
                    .any(|block| block.id == block_id)
                {
                    self.acks.insert(block_id.to_string());
                    (Ok(json!({"id": block_id, "acked": true})), Vec::new())
                } else {
                    (Err("Rejected"), Vec::new())
                }
            }
            "resize" | "focus" => (Err("Rejected"), Vec::new()),
            "occupant.report_state" => {
                let name = params
                    .get("name")
                    .and_then(|name| name.as_str())
                    .unwrap_or("");
                let state = params
                    .get("state")
                    .and_then(|state| state.as_str())
                    .unwrap_or("");
                match self.report_occupant(name, state) {
                    Ok(occupant) => (Ok(occupant), Vec::new()),
                    Err(message) => (Err(message), Vec::new()),
                }
            }
            "occupant.list" => (Ok(self.occupant_list()), Vec::new()),
            "ask.list" => (Ok(self.asks_json()), Vec::new()),
            "ask.open" => {
                let prompt = params
                    .get("prompt")
                    .and_then(|prompt| prompt.as_str())
                    .unwrap_or("");
                let occupant = params
                    .get("occupant")
                    .and_then(|name| name.as_str())
                    .filter(|name| !name.is_empty());
                let choices = parse_choices(params.get("choices"), self.gate.max_line());
                match choices {
                    Err(()) => (Err("Rejected"), Vec::new()),
                    Ok(_) if prompt.is_empty() => (Err("Rejected"), Vec::new()),
                    Ok(choices) => {
                        if let Some(name) = occupant {
                            self.reap();
                            if self.occupants.iter().any(|occupant| occupant.name == name) {
                                (Ok(self.open_ask(prompt, Some(name), choices)), Vec::new())
                            } else {
                                (Err("Rejected"), Vec::new())
                            }
                        } else {
                            (Ok(self.open_ask(prompt, None, choices)), Vec::new())
                        }
                    }
                }
            }
            "view.answer" => {
                let ask_id = params.get("id").and_then(|id| id.as_str()).unwrap_or("");
                let choice = params
                    .get("choice")
                    .and_then(|choice| choice.as_str())
                    .unwrap_or("");
                let Some(principal) = view else {
                    return (rpc_error(&id, "Rejected"), Vec::new());
                };
                match self.answer_ask(ask_id, choice, principal) {
                    Some((ask, keys)) => (Ok(ask), keys),
                    None => (Err("Rejected"), Vec::new()),
                }
            }
            _ => (Err("Rejected"), Vec::new()),
        };
        let response = match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
            Err(message) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32000, "message": message}
            })
            .to_string(),
        };
        (response, bytes)
    }

    pub(crate) fn listed(
        &self,
        since: Option<u64>,
        filter: Option<&str>,
    ) -> Result<Vec<Value>, &'static str> {
        if let Some(filter) = filter {
            if !matches!(
                filter,
                "prompt" | "input" | "running" | "finished" | "aborted" | "failed"
            ) {
                return Err("Rejected");
            }
        }
        let rows = self
            .machine
            .blocks()
            .iter()
            .filter(|block| {
                if let Some(since) = since {
                    let seq = block.id.parse::<u64>().unwrap_or(0);
                    if seq <= since {
                        return false;
                    }
                }
                match filter {
                    None => true,
                    Some("failed") => {
                        block.state == "finished" && block.exit_code.unwrap_or(0) != 0
                    }
                    Some(state) => block.state == state,
                }
            })
            .map(block_json)
            .collect();
        Ok(rows)
    }

    pub(crate) fn asks_json(&self) -> Value {
        let rows = self
            .asks
            .iter()
            .map(|ask| {
                json!({
                    "id": ask.id,
                    "prompt": ask.prompt,
                    "state": if ask.cancelled {
                        "cancelled"
                    } else if ask.open {
                        "open"
                    } else {
                        "answered"
                    },
                    "choice": ask.answer,
                    "occupant": ask.occupant,
                    "choices": ask.choices.iter().map(|(label, _)| label).collect::<Vec<_>>(),
                })
            })
            .collect();
        Value::Array(rows)
    }

    pub(crate) fn occupants_json(&mut self) -> Value {
        self.occupant_list()
    }

    pub(crate) fn occupant_row(&self, name: &str) -> Option<Value> {
        let state = self.visible_state(name)?;
        Some(json!({"name": name, "state": state}))
    }

    fn read_pane(&self, params: &Value) -> Result<Value, &'static str> {
        let target = params
            .get("target")
            .and_then(|target| target.as_str())
            .unwrap_or("live");
        let max = params
            .get("max_bytes")
            .and_then(|max| max.as_u64())
            .unwrap_or(u64::MAX);
        match target {
            "live" => Ok(json!({"target": "live", "text": clip(&self.screen, max)})),
            "block" => {
                let block_id = params
                    .get("block_id")
                    .and_then(|id| id.as_str())
                    .unwrap_or("");
                let mode = params
                    .get("mode")
                    .and_then(|mode| mode.as_str())
                    .unwrap_or("head");
                let text = present(
                    &self.logical_block(block_id)?,
                    mode,
                    max,
                    params.get("from").and_then(|from| from.as_u64()),
                    params.get("to").and_then(|to| to.as_u64()),
                )?;
                Ok(json!({"target": "block", "text": text}))
            }
            "scrollback" => {
                let Some(offset) = params.get("raw_off").and_then(|offset| offset.as_u64()) else {
                    return Err("Rejected");
                };
                let (start, bytes) = self.machine.pane_log().slice(offset as usize, usize::MAX);
                let raw = String::from_utf8_lossy(bytes);
                Ok(json!({
                    "target": "scrollback",
                    "raw_off": start,
                    "text": clip(&raw, max),
                }))
            }
            _ => Err("Rejected"),
        }
    }

    fn block_get(&self, params: &Value) -> Result<Value, &'static str> {
        let block_id = params.get("id").and_then(|id| id.as_str()).unwrap_or("");
        let block = self
            .machine
            .blocks()
            .iter()
            .find(|block| block.id == block_id)
            .ok_or("Rejected")?;
        let mut value = block_json(block);
        if let Some(spec) = params.get("output") {
            let mode = spec
                .get("mode")
                .and_then(|mode| mode.as_str())
                .unwrap_or("");
            let max = spec
                .get("max_bytes")
                .and_then(|max| max.as_u64())
                .unwrap_or(u64::MAX);
            let text = present(
                &self.logical_block(block_id)?,
                mode,
                max,
                spec.get("from").and_then(|from| from.as_u64()),
                spec.get("to").and_then(|to| to.as_u64()),
            )?;
            value["output"] = json!(text);
        } else if let Some(bytes) = self.machine.output(block_id) {
            value["output"] = json!(String::from_utf8_lossy(&bytes));
        }
        Ok(value)
    }

    fn logical_block(&self, id: &str) -> Result<String, &'static str> {
        let block = self
            .machine
            .blocks()
            .iter()
            .find(|block| block.id == id)
            .ok_or("Rejected")?;
        if block.fullscreen {
            return Ok(String::new());
        }
        let bytes = self.machine.output(id).unwrap_or_default();
        if bytes.len() <= READ_CAP {
            return Ok(crate::logical_text(&bytes, 80));
        }
        // The two ends, from and to a line, so no escape sequence is cut.
        let (head, tail) = (&bytes[..READ_CAP / 2], &bytes[bytes.len() - READ_CAP / 2..]);
        let head_end = head
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(head.len(), |n| n + 1);
        let tail_start = tail.iter().position(|b| *b == b'\n').map_or(0, |n| n + 1);
        Ok(format!(
            "{}\n{}",
            crate::logical_text(&head[..head_end], 80),
            crate::logical_text(&tail[tail_start..], 80)
        ))
    }

    /// Whether output from `from` on matches. A miss moves `from` to the last line,
    /// which may still grow, so a poll reads only what is new.
    fn output_matches(&self, pattern: &str, from: &Cell<usize>) -> bool {
        if self
            .machine
            .blocks()
            .iter()
            .any(|block| block.fullscreen && block.state == "running")
        {
            return false;
        }
        let log = self.machine.pane_log();
        loop {
            let (start, bytes) = log.slice(from.get(), from.get().max(log.start()) + READ_CAP);
            if linear_match(pattern, &crate::logical_text(bytes, 80)) == Ok(true) {
                return true;
            }
            let more = start + bytes.len() < log.end();
            let line = bytes
                .iter()
                .rposition(|b| matches!(b, b'\n' | b'\r'))
                .map(|n| n + 1);
            from.set(start + line.unwrap_or(if more { bytes.len() } else { 0 }));
            if !more {
                return false;
            }
        }
    }

    fn finish_run(
        &mut self,
        command: &str,
        alt: bool,
        mouse: bool,
        key: Option<&str>,
        wait_for: bool,
    ) -> (Result<Value, &'static str>, Vec<u8>) {
        if !self.integration && !wait_for {
            return (Err("NoIntegration"), Vec::new());
        }
        match self.run_command(command, alt, mouse) {
            Ok(block) => {
                if let Some(key) = key {
                    if let Some(id) = block.get("id").and_then(|id| id.as_str()) {
                        self.keys.insert(key.to_string(), id.to_string());
                    }
                }
                let mut bytes = command.as_bytes().to_vec();
                bytes.push(b'\n');
                (Ok(block), bytes)
            }
            Err(message) => (Err(message), Vec::new()),
        }
    }

    fn run_command(
        &mut self,
        command: &str,
        alt: bool,
        mouse: bool,
    ) -> Result<Value, &'static str> {
        if self.ask_is_open() || !self.pending.is_empty() || !self.editor_open(alt, mouse) {
            return Err("Busy");
        }
        if command.len() > self.gate.max_line() {
            return Err("Rejected");
        }
        if self.gate.lease().is_some() || self.gate.acquire(API).is_err() {
            return Err("Busy");
        }
        let principal = self.account.clone().unwrap_or_else(|| API.to_string());
        if !self.machine.set_submitted(command, "api", &principal) {
            let _ = self.gate.release(API);
            return Err("Busy");
        }
        let block = self.machine.blocks().last().expect("block");
        Ok(block_json(block))
    }

    fn rerun(
        &mut self,
        id: &str,
        alt: bool,
        mouse: bool,
    ) -> Result<(Value, Vec<u8>), &'static str> {
        if self.ask_is_open() || !self.pending.is_empty() || !self.editor_open(alt, mouse) {
            return Err("Busy");
        }
        let found = self.machine.blocks().iter().find(|block| block.id == id);
        let Some(block) = found else {
            return Err("Rejected");
        };
        let Some(command) = block.command_typed.clone() else {
            return Err("Rejected");
        };
        let cwd = block.cwd.clone();
        if command.is_empty() || command.len() > self.gate.max_line() {
            return Err("Rejected");
        }
        if self.gate.lease().is_some() || self.gate.acquire(API).is_err() {
            return Err("Busy");
        }
        let principal = self.account.clone().unwrap_or_else(|| API.to_string());
        if !self.machine.set_submitted(&command, "api", &principal) {
            let _ = self.gate.release(API);
            return Err("Busy");
        }
        let block = self.machine.blocks().last().expect("block");
        Ok((block_json(block), rerun_line(&command, cwd.as_deref())))
    }

    fn start_occupant(
        &mut self,
        name: &str,
        command: &str,
        alt: bool,
        mouse: bool,
    ) -> Result<Value, &'static str> {
        self.reap();
        if self.ask_is_open() || !self.editor_open(alt, mouse) {
            return Err("Busy");
        }
        if command.is_empty()
            || !valid_name(name)
            || self.occupants.iter().any(|occupant| occupant.name == name)
        {
            return Err("Rejected");
        }
        let child = Command::new("sh")
            .arg("-c")
            .arg(command)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Rejected")?;
        self.occupants.push(Occupant {
            name: name.to_string(),
            reported: "unknown".to_string(),
            reported_once: false,
            child,
        });
        Ok(json!({"name": name, "state": "unknown"}))
    }

    fn report_occupant(&mut self, name: &str, state: &str) -> Result<Value, &'static str> {
        self.reap();
        let reported = match state {
            "working" | "idle" | "done" => state,
            _ => "unknown",
        };
        {
            let Some(occupant) = self
                .occupants
                .iter_mut()
                .find(|occupant| occupant.name == name)
            else {
                return Err("Rejected");
            };
            occupant.reported = reported.to_string();
            occupant.reported_once = true;
        }
        let visible = self.visible_state(name).expect("occupant");
        Ok(json!({"name": name, "state": visible}))
    }

    fn occupant_list(&mut self) -> Value {
        self.reap();
        let blocked: Vec<String> = self
            .asks
            .iter()
            .filter(|ask| ask.open)
            .filter_map(|ask| ask.occupant.clone())
            .collect();
        let rows = self
            .occupants
            .iter()
            .map(|occupant| {
                let state = if blocked.iter().any(|name| name == &occupant.name) {
                    "blocked"
                } else {
                    occupant.reported.as_str()
                };
                json!({"name": occupant.name, "state": state})
            })
            .collect();
        Value::Array(rows)
    }

    fn visible_state(&self, name: &str) -> Option<String> {
        let occupant = self
            .occupants
            .iter()
            .find(|occupant| occupant.name == name)?;
        if self
            .asks
            .iter()
            .any(|ask| ask.open && ask.occupant.as_deref() == Some(name))
        {
            Some("blocked".to_string())
        } else {
            Some(occupant.reported.clone())
        }
    }

    fn reap(&mut self) {
        self.occupants
            .retain_mut(|occupant| matches!(occupant.child.try_wait(), Ok(None)));
    }

    pub(crate) fn offer_resume(&mut self, pane: &str) -> Option<Value> {
        if self.resume.is_none() || !self.editor_open(false, false) {
            return None;
        }
        let name = self.resume.take()?;
        let command = match name.as_str() {
            "claude" => "claude --continue",
            "codex" => "codex resume --last",
            "grok" => "grok --continue",
            "opencode" => "opencode --continue",
            _ => return None,
        };
        let id = format!("resume-{pane}");
        self.resume_id = Some(id.clone());
        let row = self.add_ask(
            id,
            &format!("Resume {name}?"),
            None,
            vec![
                ("Resume".into(), format!("{command}\r")),
                ("Skip".into(), String::new()),
            ],
        );
        Some(row)
    }

    fn cancel_resume(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.resume = None;
        if let Some(id) = self.resume_id.take() {
            if let Some(ask) = self.asks.iter_mut().find(|a| a.id == id && a.open) {
                ask.open = false;
                ask.cancelled = true;
            }
        }
    }

    pub(crate) fn extension_ask(
        &mut self,
        owner: &str,
        pane: &str,
        prompt: &str,
        labels: Vec<String>,
    ) -> Value {
        let id = format!("ext:{owner}:{pane}:{}", self.next_ask);
        self.next_ask += 1;
        self.add_ask(
            id,
            prompt,
            None,
            labels
                .into_iter()
                .map(|label| (label, String::new()))
                .collect(),
        )
    }

    pub(crate) fn cancel_extension_asks(&mut self, owner: &str, id: Option<&str>) -> Vec<Value> {
        let prefix = format!("ext:{owner}:");
        let mut cancelled = Vec::new();
        for ask in &mut self.asks {
            if ask.open && ask.id.starts_with(&prefix) && id.is_none_or(|id| ask.id == id) {
                ask.open = false;
                ask.cancelled = true;
                cancelled.push(json!({"id":ask.id,"state":"cancelled"}));
            }
        }
        cancelled
    }

    fn open_ask(
        &mut self,
        prompt: &str,
        occupant: Option<&str>,
        choices: Vec<(String, String)>,
    ) -> Value {
        let id = self.next_ask.to_string();
        self.next_ask += 1;
        self.add_ask(id, prompt, occupant, choices)
    }
    fn add_ask(
        &mut self,
        id: String,
        prompt: &str,
        occupant: Option<&str>,
        choices: Vec<(String, String)>,
    ) -> Value {
        self.asks.push(Ask {
            id: id.clone(),
            prompt: prompt.to_string(),
            open: true,
            cancelled: false,
            answer: None,
            occupant: occupant.map(str::to_string),
            choices,
        });
        json!({"id": id, "prompt": prompt, "state": "open"})
    }

    /// Closes the ask and returns the keys to write: the declared keys for that label,
    /// or nothing when the ask declared no choices. An undeclared label leaves it open.
    fn answer_ask(&mut self, id: &str, choice: &str, principal: &str) -> Option<(Value, Vec<u8>)> {
        let ask = self.asks.iter_mut().find(|ask| ask.open && ask.id == id)?;
        if choice.is_empty() {
            return None;
        }
        let keys = if ask.choices.is_empty() {
            Vec::new()
        } else {
            let (_, keys) = ask.choices.iter().find(|(label, _)| label == choice)?;
            if !keys.is_empty() {
                self.machine.route_answer(keys, "client", principal);
            }
            keys.as_bytes().to_vec()
        };
        ask.open = false;
        ask.answer = Some(choice.to_string());
        let row = json!({
            "id": ask.id,
            "prompt": ask.prompt,
            "state": "answered",
            "choice": choice,
        });
        Some((row, keys))
    }

    /// An open ask that freezes this pane's prompt. An extension's ask is only an alert.
    fn ask_is_open(&self) -> bool {
        self.asks
            .iter()
            .any(|ask| ask.open && !ask.id.starts_with("ext:"))
    }

    fn ask_prompt(&self) -> Option<&str> {
        self.asks
            .iter()
            .rev()
            .find(|ask| ask.open)
            .map(|ask| ask.prompt.as_str())
    }

    pub fn status(&self, alt: bool, mouse: bool) -> String {
        if let Some(prompt) = self.ask_prompt() {
            return format!("ask {prompt}");
        }
        if alt {
            return "alt".to_string();
        }
        if mouse {
            return "mouse".to_string();
        }
        let Some(block) = self.machine.blocks().last() else {
            return "raw".to_string();
        };
        let command = block.command_typed.as_deref().unwrap_or("");
        match block.state {
            "prompt" | "input" if self.editor_open(alt, mouse) => {
                if self.pending.is_empty() {
                    match self.last_exit() {
                        Some(code) => format!("edit  exit {code}"),
                        None => "edit".to_string(),
                    }
                } else {
                    format!("edit {}", self.pending)
                }
            }
            "running" => format!("running {command}"),
            "finished" => match block.exit_code {
                Some(code) => format!("done exit {code}"),
                None => "done".to_string(),
            },
            "prompt" | "input" => "prompt".to_string(),
            other => other.to_string(),
        }
    }

    fn last_exit(&self) -> Option<i32> {
        self.machine
            .blocks()
            .iter()
            .rev()
            .find(|block| block.state == "finished")
            .and_then(|block| block.exit_code)
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        for occupant in &mut self.occupants {
            let _ = occupant.child.kill();
            let _ = occupant.child.wait();
        }
    }
}

fn ignores_typing(keys: &str) -> bool {
    keys == "\x1b"
        || keys == "\t"
        || keys == "\x1b[Z"
        || keys.starts_with("\x1b[5~")
        || keys.starts_with("\x1b[6~")
}

fn native_gate() -> Gate {
    let mut gate = Gate::new(24, 80);
    gate.attach(NATIVE, Kind::Native, 24, 80);
    let _ = gate.focus_native(NATIVE);
    gate.attach(API, Kind::Control, 24, 80);
    gate
}

pub(crate) fn rpc_ok(id: &Value, result: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

pub(crate) fn rpc_error(id: &Value, message: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": -32000, "message": message}
    })
    .to_string()
}

fn timeout_of(params: &Value) -> u64 {
    params
        .get("timeout")
        .and_then(|timeout| timeout.as_u64())
        .unwrap_or(30_000)
        .min(60_000)
}

fn since_of(params: &Value) -> Option<u64> {
    params.get("since").and_then(|since| since.as_u64())
}

fn present(
    text: &str,
    mode: &str,
    max_bytes: u64,
    from: Option<u64>,
    to: Option<u64>,
) -> Result<String, &'static str> {
    let collapsed = collapse_lines(text);
    let source = if mode == "collapsed" {
        collapsed.as_str()
    } else {
        text
    };
    match mode {
        "head" => Ok(clip(source, max_bytes).to_string()),
        "tail" => Ok(tail_bytes(source, max_bytes)),
        "range" => {
            let (Some(from), Some(to)) = (from, to) else {
                return Err("Rejected");
            };
            Ok(byte_range(source, from, to))
        }
        "collapsed" => {
            if source.len() as u64 <= max_bytes {
                Ok(source.to_string())
            } else {
                let head = max_bytes / 2;
                let mut out = clip(source, head).to_string();
                out.push('\n');
                out.push_str(&tail_bytes(source, max_bytes.saturating_sub(head)));
                Ok(out)
            }
        }
        _ => Err("Rejected"),
    }
}

fn collapse_lines(text: &str) -> String {
    let mut out = String::new();
    let mut previous: Option<String> = None;
    for line in text.split_inclusive('\n') {
        let key = line.trim_end_matches('\n').to_string();
        if previous.as_deref() == Some(key.as_str()) {
            continue;
        }
        previous = Some(key);
        out.push_str(line);
    }
    out
}

fn tail_bytes(text: &str, max_bytes: u64) -> String {
    if text.len() as u64 <= max_bytes {
        return text.to_string();
    }
    let mut start = text.len() - max_bytes as usize;
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_string()
}

fn byte_range(text: &str, from: u64, to: u64) -> String {
    let mut start = (from as usize).min(text.len());
    let mut end = (to as usize).min(text.len());
    if start >= end {
        return String::new();
    }
    while start < end && !text.is_char_boundary(start) {
        start += 1;
    }
    while end > start && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[start..end].to_string()
}

/// Literals, `.`, and `.*` only. Anything that needs backtracking is rejected.
fn linear_match(pattern: &str, text: &str) -> Result<bool, ()> {
    if pattern.is_empty() {
        return Err(());
    }
    let parts = split_pattern(pattern)?;
    Ok(search_parts(&parts, text))
}

enum Tok {
    Lit(char),
    Any,
}

struct Part {
    toks: Vec<Tok>,
}

fn split_pattern(pattern: &str) -> Result<Vec<Part>, ()> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut parts = Vec::new();
    let mut toks = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '.' && chars.get(index + 1) == Some(&'*') {
            parts.push(Part {
                toks: std::mem::take(&mut toks),
            });
            index += 2;
            continue;
        }
        if chars[index] == '.' {
            toks.push(Tok::Any);
            index += 1;
            continue;
        }
        if matches!(
            chars[index],
            '*' | '(' | ')' | '+' | '?' | '|' | '[' | ']' | '{' | '}' | '\\' | '^' | '$'
        ) {
            return Err(());
        }
        toks.push(Tok::Lit(chars[index]));
        index += 1;
    }
    parts.push(Part { toks });
    Ok(parts)
}

fn search_parts(parts: &[Part], text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut from = 0;
    for part in parts {
        if part.toks.is_empty() {
            continue;
        }
        let Some(at) = find_part(&chars, from, part) else {
            return false;
        };
        from = at + part.toks.len();
    }
    true
}

fn find_part(chars: &[char], from: usize, part: &Part) -> Option<usize> {
    let need = part.toks.len();
    if from > chars.len() || need == 0 {
        return None;
    }
    let mut index = from;
    while index + need <= chars.len() {
        if part_at(chars, index, part) {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn part_at(chars: &[char], at: usize, part: &Part) -> bool {
    part.toks.iter().enumerate().all(|(offset, tok)| match tok {
        Tok::Any => true,
        Tok::Lit(ch) => chars.get(at + offset) == Some(ch),
    })
}

fn clip(text: &str, max_bytes: u64) -> &str {
    if text.len() as u64 <= max_bytes {
        return text;
    }
    let mut end = max_bytes as usize;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn rerun_line(command: &str, cwd: Option<&str>) -> Vec<u8> {
    let line = match cwd {
        Some(cwd) => format!("cd {} && {command}\n", shell_single(cwd)),
        None => format!("{command}\n"),
    };
    line.into_bytes()
}

fn shell_single(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn history_line(block: &Block) -> String {
    let command = block
        .command_typed
        .as_deref()
        .unwrap_or("")
        .split(['\r', '\n'])
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ⏎ ");
    let cwd = block
        .cwd
        .as_deref()
        .map(|cwd| format!("  {cwd}"))
        .unwrap_or_default();
    let via = block.via.as_deref().unwrap_or("");
    let principal = block.principal.as_deref().unwrap_or("");
    let duration = match block.duration_ms(None) {
        Some(ms) => format!("{ms}ms"),
        _ => "-".to_string(),
    };
    let outcome = match (block.state, block.exit_code) {
        ("finished", Some(code)) if code != 0 => format!("failed {code}"),
        ("finished", Some(code)) => format!("exit {code}"),
        ("finished", None) => "done".to_string(),
        ("running", _) => "running".to_string(),
        ("prompt" | "input", _) => "edit".to_string(),
        (state, _) => state.to_string(),
    };
    format!(
        "{}  {command}{cwd}  {outcome}  {duration}  {via}  {principal}",
        block.id
    )
    .replace(char::is_control, "")
}

fn block_json(block: &Block) -> Value {
    json!({
        "id": block.id,
        "state": block.state,
        "command_typed": block.command_typed,
        "routed_by": block.routed_by,
        "command_reported": block.command_reported,
        "report_verified": block.report_verified,
        "fullscreen": block.fullscreen,
        "snapshot_ref": block.snapshot_ref,
        "via": block.via,
        "principal": block.principal,
        "agent_text": block.agent_text,
        "exit_code": block.exit_code,
        "parent_id": block.parent_id,
        "host": block.host,
        "cwd": block.cwd,
    })
}

fn editable(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|ch| ch.is_ascii() && !ch.is_ascii_control())
}

/// `choices` on `ask.open`: absent means none. Otherwise a non-empty list of
/// `{label, keys}`, each non-empty, keys within the line limit, labels unique.
fn parse_choices(value: Option<&Value>, max_keys: usize) -> Result<Vec<(String, String)>, ()> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .filter(|items| !items.is_empty())
        .ok_or(())?;
    let mut choices: Vec<(String, String)> = Vec::new();
    for item in items {
        let label = item
            .get("label")
            .and_then(|label| label.as_str())
            .unwrap_or("");
        let keys = item
            .get("keys")
            .and_then(|keys| keys.as_str())
            .unwrap_or("");
        if label.is_empty() || keys.is_empty() || keys.len() > max_keys {
            return Err(());
        }
        if choices.iter().any(|(seen, _)| seen == label) {
            return Err(());
        }
        choices.push((label.to_string(), keys.to_string()));
    }
    Ok(choices)
}

/// An occupant's name: `[a-z][a-z0-9_-]{0,31}`.
fn valid_name(name: &str) -> bool {
    name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn one_read_can_finish_a_block_and_open_several_more() {
        let mut live = Live::new();
        live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
        assert_eq!(live.take_dirty_blocks().len(), 1);
        let (changes, _) = live.feed_changes(
            b"\x1b]133;D;0\x07\x1b]133;A\x07\x1b]133;B\x07\x1b]133;D;1\x07\x1b]133;A\x07",
        );
        assert_eq!(changes.len(), 3);
        assert_eq!(changes, live.take_dirty_blocks());
        assert!(live.feed_changes(b"output").0.is_empty());
        assert!(live.take_dirty_blocks().is_empty());
        live.process_exited();
        let aborted = live.take_dirty_blocks();
        assert_eq!(aborted.len(), 1);
        assert_eq!(aborted[0]["id"], changes[2]["id"]);
        assert_eq!(aborted[0]["state"], "aborted");
    }

    #[test]
    fn duration_excludes_prompt_idle_time() {
        let mut machine = Machine::new();
        machine.set_now(0);
        machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
        machine.set_now(2000);
        machine.route_keys("echo hi");
        assert!(history_line(&machine.blocks()[0]).contains("edit  -"));
        machine.feed(b"\x1b]133;C\x07");
        machine.set_now(2050);
        machine.feed(b"\x1b]133;D;0\x07");
        assert!(history_line(&machine.blocks()[0]).contains("exit 0  50ms"));
    }

    #[test]
    fn backspace_after_paste_reaches_the_shell() {
        let mut live = Live::new();
        live.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
        live.paste("ls", false, false);
        assert_eq!(live.handle_key("\x7f", false, false), b"\x7f");
    }

    #[test]
    fn enter_preserves_pasted_command() {
        for (prefix, paste, suffix, expected) in [
            ("", "echo PASTED\n", "", "echo PASTED"),
            ("echo ", "PASTED\n", "", "echo PASTED"),
            ("echo ", "first\necho sec", "ond", "echo first\necho second"),
        ] {
            let mut live = Live::new();
            live.account = Some("alice".into());
            live.machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
            assert!(live.handle_key(prefix, false, false).is_empty());
            live.paste(paste, false, false);
            assert!(live.handle_key(suffix, false, false).is_empty());
            assert_eq!(
                live.handle_key("\r", false, false),
                format!("{suffix}\n").as_bytes()
            );
            live.machine.feed(b"\x1b]133;C\x07\x1b]133;D;0\x07");
            let block = &live.machine.blocks()[0];
            assert_eq!(block.command_typed.as_deref(), Some(expected));
            assert_eq!(block.via.as_deref(), Some("client"));
            assert_eq!(block.principal.as_deref(), Some("alice"));
        }
    }

    #[test]
    fn paste_stays_on_one_line_without_merging_commands() {
        let mut machine = Machine::new();
        machine.set_now(0);
        machine.feed(b"\x1b]133;A\x07\x1b]133;B\x07");
        machine.route_keys("echo first\r\n\necho second\x07\n");
        machine.set_now(2000);
        machine.feed(b"\x1b]133;D;0\x07");
        let row = history_line(&machine.blocks()[0]);
        assert!(row.contains("echo first ⏎ echo second  exit 0  0ms"));
        assert!(!row.contains(char::is_control));
    }
}
