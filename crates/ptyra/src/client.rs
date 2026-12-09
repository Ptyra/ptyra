//! A native client is a view. The pane keeps running when the view detaches.
//! Scroll position, selection, and the clipboard are per client.

use std::collections::HashMap;

use crate::blocks::{Block, Machine};
use crate::chrome::Notice;
use crate::Screen;

struct View {
    id: u64,
    attached: bool,
    scroll: u64,
    selection: Option<String>,
    clipboard: Option<String>,
}

/// One row of the history view beside the grid.
pub struct HistoryRow {
    pub command: String,
    pub cwd: Option<String>,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub via: Option<String>,
    pub principal: Option<String>,
    pub failed: bool,
}

/// A search hit from this client's primary scrollback or the block index.
pub struct SearchHit {
    pub source: String,
    pub text: String,
}

/// The pane plus the native clients attached to it.
pub struct Desk {
    screen: Screen,
    rows: u16,
    cols: u16,
    machine: Machine,
    written: Vec<u8>,
    views: Vec<View>,
    next_id: u64,
    focused: Option<u64>,
    running: bool,
    pending: String,
    selected: Option<String>,
    now_ms: Option<u64>,
    title: String,
    tabs: Vec<String>,
    next_tab: u64,
    primary: String,
    completions: Option<Vec<String>>,
    notices: HashMap<u64, Vec<Notice>>,
}

impl Default for Desk {
    fn default() -> Self {
        Self::new()
    }
}

impl Desk {
    pub fn new() -> Self {
        let rows = 24;
        Self {
            screen: Screen::new(rows, 80),
            rows,
            cols: 80,
            machine: Machine::new(),
            written: Vec::new(),
            views: Vec::new(),
            next_id: 1,
            focused: None,
            running: true,
            pending: String::new(),
            selected: None,
            now_ms: None,
            title: "local".to_string(),
            tabs: vec!["t1".to_string()],
            next_tab: 2,
            primary: String::new(),
            completions: None,
            notices: HashMap::new(),
        }
    }

    /// A name remote hosts already ship. Not a private terminfo name.
    pub fn term() -> &'static str {
        "xterm-256color"
    }

    /// Local terminfo compile. It does not rewrite a remote command.
    pub fn terminfo_install() -> &'static str {
        "tic terminfo/xterm-256color"
    }

    pub fn remote_command(argv: &str) -> String {
        argv.to_string()
    }

    pub fn actions() -> &'static [&'static str] {
        &[
            "detach", "split", "copy", "scroll", "new_tab", "rename", "resize",
        ]
    }

    /// On-screen actions are not key bindings.
    pub fn keymap() -> &'static [&'static str] {
        &[]
    }

    pub fn needs_config() -> bool {
        false
    }

    pub fn copy_mode(&self) -> bool {
        false
    }

    pub fn copy_on_select(&self) -> bool {
        false
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn written(&self) -> &[u8] {
        &self.written
    }

    pub fn blocks(&self) -> &[Block] {
        self.machine.blocks()
    }

    pub fn attach(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.views.push(View {
            id,
            attached: true,
            scroll: self.screen.raw().len() as u64,
            selection: None,
            clipboard: None,
        });
        id
    }

    pub fn detach(&mut self, id: u64) {
        if let Some(view) = self.views.iter_mut().find(|view| view.id == id) {
            view.attached = false;
        }
        if self.focused == Some(id) {
            self.focused = None;
        }
    }

    pub fn focus(&mut self, id: u64) {
        if self.views.iter().any(|view| view.id == id && view.attached) {
            self.focused = Some(id);
        }
    }

    pub fn focused(&self) -> Option<u64> {
        self.focused
    }

    /// The editor is up only while the shell is at a prompt, the alternate
    /// screen is off, and the program has not taken the mouse.
    pub fn editor_open(&self) -> bool {
        let at_prompt = self
            .machine
            .blocks()
            .last()
            .is_some_and(|block| matches!(block.state, "prompt" | "input"));
        at_prompt && !self.screen.alternate_screen() && !self.screen.mouse_tracking()
    }

    pub fn pending_input(&self) -> &str {
        &self.pending
    }

    pub fn submit(&mut self) {
        if !self.editor_open() {
            return;
        }
        let command = self.pending.clone();
        if !self.machine.set_command_typed(&command) {
            return;
        }
        self.written.extend_from_slice(command.as_bytes());
        self.written.push(b'\n');
        self.pending.clear();
    }

    /// Selects a block. The keyboard stays where it is.
    pub fn select_block(&mut self, id: &str) {
        self.selected = Some(id.to_string());
    }

    pub fn selected_block(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Submit the selected block's typed command in that block's cwd.
    pub fn rerun(&mut self, id: &str) -> Option<Rerun> {
        if !self.editor_open() || !self.pending.is_empty() {
            return None;
        }
        let (command, cwd) = {
            let block = self.machine.blocks().iter().find(|block| block.id == id)?;
            (block.command_typed.clone()?, block.cwd.clone())
        };
        if !self.machine.set_command_typed(&command) {
            return None;
        }
        self.written.extend_from_slice(command.as_bytes());
        self.written.push(b'\n');
        Some(Rerun { command, cwd })
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        if let Some(ms) = self.now_ms {
            self.machine.set_now(ms);
        }
        self.screen.feed(bytes);
        self.machine.feed(bytes);
        self.note_primary();
        if let Some(text) = osc52_text(bytes) {
            self.deliver_clipboard(text);
        }
    }

    pub fn set_now(&mut self, ms: u64) {
        self.now_ms = Some(ms);
        self.machine.set_now(ms);
    }

    pub fn size(&self) -> (u16, u16) {
        (self.rows, self.cols)
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn tabs(&self) -> &[String] {
        &self.tabs
    }

    pub fn accepts_input(&self) -> bool {
        self.editor_open()
    }

    /// Named on-screen actions. None of them is a prefix chord.
    pub fn perform(&mut self, id: u64, action: &str) -> bool {
        if !self.attached(id) {
            return false;
        }
        match action {
            "new_tab" => {
                self.tabs.push(format!("t{}", self.next_tab));
                self.next_tab += 1;
                true
            }
            "copy" => {
                self.copy(id);
                true
            }
            "rename" | "resize" | "detach" | "split" | "scroll" => true,
            _ => false,
        }
    }

    pub fn rename(&mut self, id: u64, name: &str) {
        if self.attached(id) {
            self.title = name.to_string();
        }
    }

    /// The focused native client is the size owner.
    pub fn resize(&mut self, id: u64, rows: u16, cols: u16) -> bool {
        if self.focused != Some(id) || !self.attached(id) || rows == 0 || cols == 0 {
            return false;
        }
        self.rows = rows;
        self.cols = cols;
        true
    }

    pub fn history(&self) -> Vec<HistoryRow> {
        self.machine
            .blocks()
            .iter()
            .filter_map(|block| history_row(block, self.now_ms))
            .collect()
    }

    pub fn click_block(&mut self, id: u64, block: &str) {
        if self.attached(id) {
            self.selected = Some(block.to_string());
        }
    }

    /// A click on a grid cell. With a modifier held, it returns the cell's OSC 8 URL
    /// for the view to open. A plain click opens nothing and writes nothing (M33).
    pub fn click_cell(&mut self, id: u64, row: u16, col: u16, modifier: bool) -> Option<String> {
        if !self.attached(id) || !modifier {
            return None;
        }
        self.screen.cell(row, col).link
    }

    pub fn paste(&mut self, id: u64, text: &str) {
        if !self.attached(id) {
            return;
        }
        if self.editor_open() {
            self.pending.push_str(text);
            return;
        }
        self.written.extend_from_slice(text.as_bytes());
    }

    pub fn completions(&self) -> Option<&[String]> {
        self.completions.as_deref()
    }

    pub fn offer_completions(&mut self, items: Vec<String>) {
        self.completions = Some(items);
    }

    pub fn search(&self, id: u64, query: &str) -> Vec<SearchHit> {
        if query.is_empty() || !self.attached(id) {
            return Vec::new();
        }
        let mut hits = Vec::new();
        if self.primary.contains(query) {
            hits.push(SearchHit {
                source: "scrollback".to_string(),
                text: query.to_string(),
            });
        }
        for block in self.machine.blocks() {
            if block.fullscreen {
                continue;
            }
            let Some(command) = block.command_typed.as_deref() else {
                continue;
            };
            if command.contains(query) {
                hits.push(SearchHit {
                    source: "block".to_string(),
                    text: command.to_string(),
                });
            }
        }
        hits
    }

    pub fn notify(&mut self, id: u64, notice: Notice) {
        if !self.attached(id) {
            return;
        }
        self.notices.entry(id).or_default().push(notice);
    }

    pub fn notices(&self, id: u64) -> Vec<Notice> {
        self.notices.get(&id).cloned().unwrap_or_default()
    }

    pub fn release_mouse(&mut self, _id: u64) {}

    pub fn clear_selection(&mut self, id: u64) {
        if let Some(view) = self.views.iter_mut().find(|view| view.id == id) {
            view.selection = None;
        }
    }

    pub fn copy(&mut self, id: u64) {
        let Some(text) = self.selection(id).filter(|text| !text.is_empty()) else {
            return;
        };
        let text = text.to_string();
        if let Some(view) = self
            .views
            .iter_mut()
            .find(|view| view.id == id && view.attached)
        {
            view.clipboard = Some(text);
        }
    }

    pub fn copy_block(&mut self, id: u64, block: &str) {
        let text = self
            .machine
            .output(block)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .filter(|text| !text.is_empty())
            .or_else(|| {
                self.machine
                    .blocks()
                    .iter()
                    .find(|item| item.id == block)
                    .and_then(|item| item.command_typed.clone())
            });
        let Some(text) = text else {
            return;
        };
        if let Some(view) = self
            .views
            .iter_mut()
            .find(|view| view.id == id && view.attached)
        {
            view.clipboard = Some(text);
        }
    }

    pub fn render(&self, id: u64) -> Vec<String> {
        if !self.attached(id) {
            return Vec::new();
        }
        (0..self.rows).map(|row| self.screen.row(row)).collect()
    }

    pub fn set_scroll(&mut self, id: u64, offset: u64) {
        if let Some(view) = self.views.iter_mut().find(|view| view.id == id) {
            view.scroll = offset;
        }
    }

    pub fn scroll(&self, id: u64) -> u64 {
        self.views
            .iter()
            .find(|view| view.id == id)
            .map(|view| view.scroll)
            .unwrap_or(0)
    }

    /// Bytes of the output log at an uncompressed offset. The caller's scroll
    /// position is not the range.
    pub fn scrollback(&self, _id: u64, start: u64, end: u64) -> Vec<u8> {
        let raw = self.screen.raw();
        let start = usize::try_from(start).unwrap_or(0).min(raw.len());
        let end = usize::try_from(end).unwrap_or(raw.len()).min(raw.len());
        if start >= end {
            return Vec::new();
        }
        raw[start..end].to_vec()
    }

    pub fn select(&mut self, id: u64, text: &str) {
        if let Some(view) = self.views.iter_mut().find(|view| view.id == id) {
            view.selection = Some(text.to_string());
        }
    }

    pub fn selection(&self, id: u64) -> Option<&str> {
        self.views
            .iter()
            .find(|view| view.id == id)
            .and_then(|view| view.selection.as_deref())
    }

    pub fn clipboard(&self, id: u64) -> Option<&str> {
        self.views
            .iter()
            .find(|view| view.id == id)
            .and_then(|view| view.clipboard.as_deref())
    }

    pub fn report_mouse(&mut self, id: u64, col: u16, row: u16) {
        if !self.attached(id) || !self.screen.mouse_tracking() {
            return;
        }
        self.written.extend_from_slice(&[0x1b, b'[', b'M', 32]);
        self.written.push(32u8.saturating_add(col as u8));
        self.written.push(32u8.saturating_add(row as u8));
    }

    /// Printable keys stay in the editor while it is open. Tab, arrows, and
    /// escape sequences reach the shell. With the editor closed, every key
    /// reaches the pane. Nothing is reserved as a prefix.
    pub fn key(&mut self, id: u64, text: &str) {
        if !self.attached(id) {
            return;
        }
        if self.editor_open() && stays_with_editor(text) {
            self.pending.push_str(text);
            return;
        }
        self.written.extend_from_slice(text.as_bytes());
    }

    fn note_primary(&mut self) {
        if self.screen.alternate_screen() {
            return;
        }
        let mut frame = String::new();
        for row in 0..self.rows {
            let line = self.screen.row(row);
            if line.is_empty() {
                continue;
            }
            frame.push_str(&line);
            frame.push('\n');
        }
        if frame.is_empty() || self.primary.contains(&frame) {
            return;
        }
        self.primary.push_str(&frame);
    }

    fn attached(&self, id: u64) -> bool {
        self.views.iter().any(|view| view.id == id && view.attached)
    }

    fn deliver_clipboard(&mut self, text: String) {
        let Some(id) = self.focused else {
            return;
        };
        if let Some(view) = self
            .views
            .iter_mut()
            .find(|view| view.id == id && view.attached)
        {
            view.clipboard = Some(text);
        }
    }
}

fn history_row(block: &Block, now: Option<u64>) -> Option<HistoryRow> {
    let command = block.command_typed.clone()?;
    let duration_ms = block.opened_ms.map(|start| {
        let end = block.closed_ms.or(now).unwrap_or(start);
        end.saturating_sub(start)
    });
    Some(HistoryRow {
        command,
        cwd: block.cwd.clone(),
        exit_code: block.exit_code,
        duration_ms,
        via: block.via.clone(),
        principal: block.principal.clone(),
        failed: block.exit_code.is_some_and(|code| code != 0),
    })
}

fn stays_with_editor(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|ch| ch.is_ascii() && !ch.is_ascii_control())
}

/// The command and directory a re-run will submit.
pub struct Rerun {
    pub command: String,
    pub cwd: Option<String>,
}

pub(crate) fn osc52_text(bytes: &[u8]) -> Option<String> {
    let marker = [0x1b, b']', b'5', b'2', b';'];
    let pos = bytes
        .windows(marker.len())
        .position(|window| window == marker)?;
    let rest = &bytes[pos + marker.len()..];
    let (end, _) = crate::blocks::osc_end(rest)?.ok()?;
    let params = &rest[..end];
    let semi = params.iter().position(|byte| *byte == b';')?;
    let decoded = decode_base64(&params[semi + 1..])?;
    String::from_utf8(decoded).ok()
}

fn decode_base64(input: &[u8]) -> Option<Vec<u8>> {
    let mut values = Vec::new();
    for byte in input {
        if *byte == b'=' {
            break;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        values.push(base64_value(*byte)?);
    }
    let mut out = Vec::new();
    let mut index = 0;
    while index + 4 <= values.len() {
        let bits = (u32::from(values[index]) << 18)
            | (u32::from(values[index + 1]) << 12)
            | (u32::from(values[index + 2]) << 6)
            | u32::from(values[index + 3]);
        out.push((bits >> 16) as u8);
        out.push((bits >> 8) as u8);
        out.push(bits as u8);
        index += 4;
    }
    match values.len() - index {
        0 => {}
        2 => {
            let bits = (u32::from(values[index]) << 18) | (u32::from(values[index + 1]) << 12);
            out.push((bits >> 16) as u8);
        }
        3 => {
            let bits = (u32::from(values[index]) << 18)
                | (u32::from(values[index + 1]) << 12)
                | (u32::from(values[index + 2]) << 6);
            out.push((bits >> 16) as u8);
            out.push((bits >> 8) as u8);
        }
        _ => return None,
    }
    Some(out)
}

fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}
