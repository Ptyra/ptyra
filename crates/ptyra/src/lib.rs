//! Server library. The emulator is `libghostty-vt` (M33). See PRD section 15 for why.

/// Directory shared by the desktop server, browser and CLI for local sockets.
pub fn desktop_runtime_dir() -> std::path::PathBuf {
    use std::{env, path::PathBuf};
    #[cfg(target_os = "macos")]
    let root =
        PathBuf::from(env::var_os("HOME").expect("HOME")).join("Library/Application Support");
    #[cfg(not(target_os = "macos"))]
    let root = env::var_os("XDG_RUNTIME_DIR")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })));
    root.join("ptyra")
}

pub fn desktop_state_dir() -> std::path::PathBuf {
    #[cfg(not(target_os = "macos"))]
    use std::path::PathBuf;
    #[cfg(target_os = "macos")]
    let state = desktop_runtime_dir();
    #[cfg(not(target_os = "macos"))]
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".local/state")
        })
        .join("ptyra");
    state
}

pub mod blocks;
mod bus;
pub mod extensions;
mod worktree;
pub use bus::{ExtCall, WorktreeFinish};
pub mod frame;
mod gate;
mod ghostty;
mod grid;
pub mod guard;
pub mod index;
pub mod integrate;
pub mod kitty;
mod layout;
mod live;
mod log;
pub mod look;
mod model;
pub mod pty;
pub mod report;
pub mod stopped;
pub use bus::{Bus, ExtCmd};
pub use gate::{Gate, Kind};
pub use ghostty::{Mouse, MouseAction, MouseButton};
pub use grid::{bind_user_socket, bind_user_socket_with, Fault, Flushed, Grid, Welcome};
pub use index::Index;
pub use layout::Layout;
pub use live::{Live, PendingWait, Wait};
pub use log::{KeyResult, Log, Stream};
pub use pty::{interactive, OutEvent, PtyPane, Wake};

/// Block text for search. A fullscreen block is skipped.
const DERIVED_CAP: usize = 4096;

pub fn derived_text(bytes: &[u8], cols: u16, fullscreen: bool) -> Option<String> {
    if fullscreen {
        return None;
    }
    let bytes = if bytes.len() > DERIVED_CAP {
        &bytes[..DERIVED_CAP]
    } else {
        bytes
    };
    Some(logical_text(bytes, cols))
}

/// What `bytes` print, as logical lines: rewrites collapsed, soft wrap removed.
pub(crate) fn logical_text(bytes: &[u8], cols: u16) -> String {
    // The emulator forgets lines past its scrollback, so a long text goes in groups of lines.
    // ponytail: a program that moves the cursor up across a group is not joined.
    let mut out = String::new();
    let mut lines = bytes.split_inclusive(|byte| *byte == b'\n').peekable();
    while lines.peek().is_some() {
        let group: Vec<u8> = lines.by_ref().take(1000).flatten().copied().collect();
        let mut screen = Screen::new(24, cols);
        screen.feed(&group);
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&screen.logical_text());
    }
    out
}

/// `bytes` random bytes from the OS as lowercase hex, or `None` if it cannot read them.
pub fn random_hex(bytes: usize) -> Option<String> {
    use std::io::Read;
    let mut buf = vec![0u8; bytes];
    std::fs::File::open("/dev/urandom")
        .ok()?
        .read_exact(&mut buf)
        .ok()?;
    Some(buf.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Standard base64 with padding. Its alphabet is safe inside single quotes in any shell.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Standard base64. Padding is optional, as Kitty chunks may split it.
pub fn base64_decode(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0;
    for &byte in text {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

type SharedRow = std::sync::Arc<Vec<frame::WireCell>>;
#[derive(Clone)]
pub struct GridScreen {
    pub pane: String,
    pub buffer: frame::Buffer,
    pub rows: Vec<SharedRow>,
    pub palette: Vec<(u8, u8, u8, u8)>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct StyleRun {
    start: u16,
    end: u16,
    fg: Option<[u8; 3]>,
    bg: Option<[u8; 3]>,
    attrs: frame::Attrs,
    underline: String,
    underline_color: Option<[u8; 3]>,
}

#[derive(Clone, Default)]
struct PrimaryHistory {
    text: String,
    prompts: Vec<usize>,
    styles: Vec<Vec<StyleRun>>,
}

/// One emulator grid plus the bytes that produced it.
pub struct Screen {
    cached: std::cell::RefCell<Vec<SharedRow>>,
    stale: std::cell::Cell<bool>,
    term: ghostty::Terminal,
    /// Primary-screen scrolls so far, so an image anchor follows its row.
    scrolls: u64,
    saved_primary: Option<PrimaryHistory>,
    rows: u16,
    cols: u16,
    graphics: kitty::Graphics,
    reports: report::Splitter,
    /// The size owner's appearance: `Some(true)` dark. `None` is unknown.
    appearance: Option<bool>,
    /// When the emulator first saw the current mode 2026 update.
    sync_since: Option<std::time::Instant>,
    /// The last control sequences, for the inspector (M35).
    sequences: Sequences,
    /// A saved theme is on this emulator (M63). Frames then carry the palette.
    themed: bool,
}

/// The pane's last 32 control sequences, escaped, for `view.inspect` (M35). A
/// sequence split across reads is joined. An OSC, DCS, APC, PM, or SOS body over 64
/// bytes is cut and its length noted.
#[derive(Default)]
struct Sequences {
    ring: std::collections::VecDeque<String>,
    state: SeqState,
    /// The sequence so far, raw, capped at its introducer plus 64 body bytes.
    current: Vec<u8>,
    body: usize,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum SeqState {
    #[default]
    Ground,
    Escape,
    Csi,
    /// A string sequence. `true` once an ESC was seen inside it.
    Text(bool),
}

const SEQ_RING: usize = 32;
const SEQ_BODY: usize = 64;

impl Sequences {
    fn step(&mut self, byte: u8) {
        match self.state {
            SeqState::Ground => {
                if byte == 0x1b {
                    self.begin();
                }
            }
            SeqState::Escape => {
                self.current.push(byte);
                match byte {
                    b'[' => self.state = SeqState::Csi,
                    b']' | b'P' | b'_' | b'^' | b'X' => self.state = SeqState::Text(false),
                    0x1b => self.begin(),
                    0x20..=0x2f => {}
                    _ => self.finish(),
                }
            }
            SeqState::Csi => {
                if byte == 0x1b {
                    self.finish();
                    self.begin();
                    return;
                }
                self.current.push(byte);
                if (0x40..=0x7e).contains(&byte) {
                    self.finish();
                }
            }
            SeqState::Text(escaped) => {
                if escaped {
                    if byte == b'\\' {
                        self.current.extend_from_slice(b"\x1b\\");
                        self.finish();
                    } else {
                        self.finish();
                        self.begin();
                        self.step(byte);
                    }
                } else if byte == 0x1b {
                    self.state = SeqState::Text(true);
                } else if byte == 0x07 {
                    self.current.push(byte);
                    self.finish();
                } else {
                    self.body += 1;
                    if self.body <= SEQ_BODY {
                        self.current.push(byte);
                    }
                }
            }
        }
    }

    fn begin(&mut self) {
        self.current.clear();
        self.current.push(0x1b);
        self.body = 0;
        self.state = SeqState::Escape;
    }

    fn finish(&mut self) {
        let mut text = Vec::new();
        for &byte in &self.current {
            match byte {
                0x1b => text.extend_from_slice(b"\\e"),
                0x07 => text.extend_from_slice(b"\\a"),
                0x00..=0x1f | 0x7f => text.extend_from_slice(format!("\\x{byte:02x}").as_bytes()),
                _ => text.push(byte),
            }
        }
        let mut text = String::from_utf8_lossy(&text).into_owned();
        if self.body > SEQ_BODY {
            text.push_str(&format!(" ({} bytes)", self.body));
        }
        if self.ring.len() == SEQ_RING {
            self.ring.pop_front();
        }
        self.ring.push_back(text);
        self.current.clear();
        self.state = SeqState::Ground;
    }
}

/// How long a mode 2026 update may hold grid frames (M33).
pub const SYNC_CAP: std::time::Duration = std::time::Duration::from_millis(150);

/// Pane state the emulator keeps beside the cells (M33).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VtState {
    /// OSC 9;4: the state name and the percent, or -1 when the program gave none.
    pub progress: Option<(String, i32)>,
    /// OSC 22, by its CSS name. `None` is the default shape.
    pub pointer: Option<String>,
    pub kitty_flags: u8,
    /// Mode 2026 is set.
    pub sync: bool,
    /// OSC 8 spans: row, start and end as char offsets into `row(row)`, and the URL.
    pub links: Vec<(u16, usize, usize, String)>,
    /// The cursor's row and column (M34 click-to-move).
    pub cursor: (u16, u16),
    /// Mode 1 (DECCKM): arrow keys are `ESC O` rather than `ESC [`.
    pub app_cursor: bool,
    /// `Screen::takes_wheel`.
    pub wheel: bool,
    /// `Screen::mouse_tracking`.
    pub mouse: bool,
    pub bracketed: bool,
}

/// `GhosttyMouseShape` order.
const POINTER_SHAPES: [&str; 34] = [
    "default",
    "context-menu",
    "help",
    "pointer",
    "progress",
    "wait",
    "cell",
    "crosshair",
    "text",
    "vertical-text",
    "alias",
    "copy",
    "move",
    "no-drop",
    "not-allowed",
    "grab",
    "grabbing",
    "all-scroll",
    "col-resize",
    "row-resize",
    "n-resize",
    "e-resize",
    "s-resize",
    "w-resize",
    "ne-resize",
    "nw-resize",
    "se-resize",
    "sw-resize",
    "ew-resize",
    "ns-resize",
    "nesw-resize",
    "nwse-resize",
    "zoom-in",
    "zoom-out",
];

/// What one column holds. Width 0 is the spacer after a width-2 glyph.
pub struct Cell {
    pub text: String,
    pub width: u8,
    pub attrs: frame::Attrs,
    pub underline: String,
    /// Palette colors are resolved to RGB. `Default` is the server's default color.
    pub fg: frame::Color,
    pub bg: frame::Color,
    pub underline_color: frame::Color,
    pub link: Option<String>,
}

impl Screen {
    /// # Panics
    ///
    /// Panics if `rows` or `cols` is 0. A pane always has a real size.
    pub fn new(rows: u16, cols: u16) -> Self {
        assert!(rows > 0 && cols > 0, "a pane always has a real size");
        Self {
            term: ghostty::Terminal::new(rows, cols),
            scrolls: 0,
            saved_primary: None,
            rows,
            cols,
            graphics: kitty::Graphics::default(),
            reports: report::Splitter::default(),
            appearance: None,
            sync_since: None,
            sequences: Sequences::default(),
            cached: Default::default(),
            stale: true.into(),
            themed: false,
        }
    }

    fn rows(&self) -> std::cell::Ref<'_, Vec<SharedRow>> {
        if self.stale.replace(false) {
            let mut rows = self.cached.borrow_mut();
            let dirty = self.term.dirty_rows(self.rows);
            let palette = self.term.palette();
            rows.resize_with(self.rows.into(), Default::default);
            for (y, row) in rows.iter_mut().enumerate() {
                if dirty[y] == 0 && !row.is_empty() {
                    continue;
                }
                *row = std::sync::Arc::new(
                    (0..self.cols)
                        .map(|x| {
                            let c = self.cell_in(palette.as_ref(), false, y as u32, x);
                            frame::WireCell {
                                text: c.text,
                                width: c.width,
                                attrs: c.attrs,
                                underline: frame::Underline {
                                    style: c.underline,
                                    color: c.underline_color,
                                },
                                link: c.link,
                                fg: c.fg,
                                bg: c.bg,
                            }
                        })
                        .collect(),
                );
            }
        }
        self.cached.borrow()
    }

    pub fn grid_screen(&self, pane: &str) -> GridScreen {
        GridScreen {
            pane: pane.to_owned(),
            buffer: if self.alternate_screen() {
                frame::Buffer::Alt
            } else {
                frame::Buffer::Primary
            },
            rows: self.rows().clone(),
            palette: self.frame_palette(),
        }
    }

    /// 259 palette entries while a theme is set: 256 colors, then foreground,
    /// background, cursor. Empty otherwise, as before M63.
    fn frame_palette(&self) -> Vec<(u8, u8, u8, u8)> {
        if !self.themed {
            return Vec::new();
        }
        let Some(palette) = self.term.palette() else {
            return Vec::new();
        };
        let Some([fg, bg, cursor]) = self.term.colors() else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(259);
        for [r, g, b] in palette {
            out.push((r, g, b, 255));
        }
        out.push((fg[0], fg[1], fg[2], 255));
        out.push((bg[0], bg[1], bg[2], 255));
        out.push((cursor[0], cursor[1], cursor[2], 255));
        out
    }

    pub fn snapshot(&self, pane: &str, seq: u64) -> frame::Snapshot {
        let grid = self.grid_screen(pane);
        frame::Snapshot {
            pane: grid.pane,
            seq,
            buffer: grid.buffer,
            rows: grid.rows.iter().map(|r| r.as_ref().clone()).collect(),
            palette: grid.palette,
        }
    }

    /// The grid as SGR for a host terminal. Default colors stay unset, so the
    /// host theme shows through. A visible cursor is drawn inverse.
    pub fn paint(&self) -> String {
        let mut rows = self.snapshot("", 0).rows;
        let (crow, ccol, visible) = self.cursor();
        if visible {
            if let Some(row) = rows.get_mut(usize::from(crow)) {
                let col = usize::from(ccol);
                if row.get(col).is_some_and(|cell| cell.width == 0) {
                    if let Some(cell) = col.checked_sub(1).and_then(|prev| row.get_mut(prev)) {
                        cell.attrs.inverse = !cell.attrs.inverse;
                    }
                }
                if let Some(cell) = row.get_mut(col) {
                    cell.attrs.inverse = !cell.attrs.inverse;
                }
            }
        }
        let mut out = String::new();
        for (y, row) in rows.iter_mut().enumerate() {
            if y > 0 {
                out.push('\n');
            }
            while row.last().is_some_and(blank_default) {
                row.pop();
            }
            write_row(&mut out, row);
        }
        out
    }

    /// A new size for the emulator. Zero rows or columns is ignored.
    pub fn resize(&mut self, rows: u16, cols: u16) {
        if rows > 0 && cols > 0 && self.term.resize(rows, cols) {
            self.cached.get_mut().clear();
            self.stale.set(true);
            self.rows = rows;
            self.cols = cols;
            self.sync_since = None;
        }
    }

    /// Kitty graphics commands go to the side table. OSC 7701 reports are dropped.
    /// Everything else goes to the emulator.
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut clean = Vec::new();
        for part in self.reports.scan(bytes) {
            if let report::Part::Text(text) = part {
                clean.extend(text);
            }
        }
        // The formatter reads only the active screen. Save the primary just before
        // the final byte switches screens, including a CSI split across reads.
        let mut start = 0;
        for (i, &byte) in clean.iter().enumerate() {
            if byte == b'h'
                && self.sequences.state == SeqState::Csi
                && self
                    .sequences
                    .current
                    .strip_prefix(b"\x1b[?")
                    .is_some_and(|modes| {
                        modes
                            .split(|&b| b == b';')
                            .any(|m| matches!(m, b"47" | b"1047" | b"1049"))
                    })
            {
                self.feed_grid(&clean[start..i]);
                start = i;
                if !self.term.alternate() {
                    self.saved_primary = Some(self.primary_history(true));
                }
            }
            self.sequences.step(byte);
        }
        self.feed_grid(&clean[start..]);
        if !self.term.alternate() {
            self.saved_primary = None;
        }
    }

    fn primary_history(&self, styled: bool) -> PrimaryHistory {
        if self.term.alternate() {
            return self.saved_primary.clone().unwrap_or_default();
        }
        let text = self.term.logical_text(false);
        let prompts = (0..text.lines().count())
            .filter(|&i| self.term.prompt_row(i as u32))
            .collect();
        let mut styles = Vec::new();
        if styled {
            let palette = self.term.palette();
            let mut ids = vec![0; usize::from(self.cols)];
            for (y, _) in text.lines().enumerate() {
                let mut runs = Vec::new();
                if self.term.style_ids(y as u32, &mut ids) {
                    let mut start = 0;
                    for group in ids.chunk_by(|a, b| a == b) {
                        let end = start + group.len() as u16;
                        if group[0] != 0 {
                            let cell = self.cell_in(palette.as_ref(), true, y as u32, start);
                            let rgb = |color| match color {
                                frame::Color::Rgb(r, g, b) => Some([r, g, b]),
                                _ => None,
                            };
                            runs.push(StyleRun {
                                start,
                                end,
                                fg: rgb(cell.fg),
                                bg: rgb(cell.bg),
                                attrs: cell.attrs,
                                underline: cell.underline,
                                underline_color: rgb(cell.underline_color),
                            });
                        }
                        start = end;
                    }
                }
                styles.push(runs);
            }
        }
        PrimaryHistory {
            text,
            prompts,
            styles,
        }
    }

    fn feed_grid(&mut self, bytes: &[u8]) {
        self.stale.set(true);
        for part in self.graphics.scan(bytes) {
            match part {
                kitty::Part::Text(text) => {
                    // ponytail: scrolls are counted by a tracked bottom-row cell, so a chunk that
                    // scrolls a full screen or more counts as `rows`, which already puts every
                    // older anchor off the grid. A chunk that starts on the alternate screen
                    // counts none, as vt100's callback did.
                    if self.term.alternate() {
                        self.term.feed(&text);
                    } else {
                        let moved = self.term.feed_tracking(self.rows - 1, &text);
                        self.scrolls += u64::from(moved.unwrap_or(self.rows));
                    }
                    self.graphics.note_text(&text, self.scrolls, self.rows);
                }
                kitty::Part::Command(command) => {
                    let (row, col) = self.term.cursor();
                    self.graphics.apply(&command, row, col, self.scrolls);
                }
            }
        }
        // ponytail: sampled once per feed, so a set and reset inside one chunk never holds.
        self.sync_since = if self.sync() {
            self.sync_since.or_else(|| Some(std::time::Instant::now()))
        } else {
            None
        };
    }

    pub fn images(&self) -> Vec<kitty::Image> {
        self.graphics.images(self.scrolls, self.rows)
    }

    /// Progress, pointer shape, kitty keyboard flags, mode 2026, and link spans (M33).
    pub fn vt_state(&self) -> VtState {
        let (state, value) = self.term.progress();
        let progress = match state {
            1 => Some("set"),
            2 => Some("error"),
            3 => Some("indeterminate"),
            4 => Some("pause"),
            _ => None,
        }
        .map(|name| (name.to_string(), value));
        let pointer = self
            .term
            .mouse_shape()
            .filter(|shape| *shape > 0)
            .and_then(|shape| POINTER_SHAPES.get(usize::try_from(shape).ok()?))
            .map(|name| (*name).to_string());
        VtState {
            progress,
            pointer,
            kitty_flags: self.term.kitty_flags(),
            sync: self.sync(),
            links: self.links(),
            cursor: self.term.cursor(),
            bracketed: self.term.mode(2004) == Some(true),
            app_cursor: self.term.mode(1) == Some(true),
            wheel: self.takes_wheel(),
            mouse: self.mouse_tracking(),
        }
    }

    pub fn sync(&self) -> bool {
        self.term.mode(2026) == Some(true)
    }

    /// A mode 2026 update is open and younger than `SYNC_CAP`.
    pub fn held(&self) -> bool {
        self.sync_since
            .is_some_and(|since| since.elapsed() < SYNC_CAP)
    }

    /// Spans of cells that share one OSC 8 URL, in `row` text offsets.
    fn links(&self) -> Vec<(u16, usize, usize, String)> {
        let mut spans = Vec::new();
        for row in 0..self.rows {
            let mut at = 0usize;
            let mut open: Option<(usize, String)> = None;
            for cell in self.rows()[usize::from(row)].iter() {
                if cell.width == 0 {
                    continue;
                }
                if open.as_ref().map(|(_, url)| url) != cell.link.as_ref() {
                    if let Some((start, url)) = open.take() {
                        spans.push((row, start, at, url));
                    }
                    open = cell.link.clone().map(|url| (at, url));
                }
                at += cell.text.chars().count().max(1);
            }
            if let Some((start, url)) = open {
                spans.push((row, start, at, url));
            }
        }
        spans
    }

    /// Sets the size owner's appearance. Returns the mode 2031 report the program
    /// asked for, if it changed and the program set 2031. The caller writes it.
    pub fn set_appearance(&mut self, dark: Option<bool>) -> Vec<u8> {
        if dark == self.appearance {
            return Vec::new();
        }
        self.appearance = dark;
        self.cached.get_mut().clear();
        self.stale.set(true);
        self.term.set_appearance(dark);
        match dark {
            Some(dark) if self.term.mode(2031) == Some(true) => {
                format!("\x1b[?997;{}n", if dark { 1 } else { 2 }).into_bytes()
            }
            _ => Vec::new(),
        }
    }

    /// Sets the emulator's default colors. `None` restores today's. Clears the row
    /// cache so text already on screen is read again with the new palette (M63).
    pub fn set_colors(&mut self, colors: Option<&look::Colors>) {
        self.cached.get_mut().clear();
        self.stale.set(true);
        match colors.and_then(look::Colors::rgb_bytes) {
            Some(rgb) => {
                self.themed = true;
                self.term.set_colors(Some(&rgb));
            }
            None => {
                self.themed = false;
                self.term.set_colors(None);
            }
        }
    }

    /// The last control sequences the program sent, oldest first, escaped (M35).
    pub fn sequences(&self) -> Vec<String> {
        self.sequences.ring.iter().cloned().collect()
    }

    /// The cursor's row and column, and whether it is shown (DECTCEM).
    pub fn cursor(&self) -> (u16, u16, bool) {
        let (row, col) = self.term.cursor();
        (row, col, self.term.mode(25) != Some(false))
    }

    /// The cursor's shape the program chose (DECSCUSR): `block`, `bar`, or `underline`.
    pub fn cursor_shape(&self) -> &'static str {
        // Reading the rows brings the emulator's render state, which holds the shape, up to date.
        drop(self.rows());
        match self.term.cursor_style() {
            0 => "bar",
            2 => "underline",
            _ => "block",
        }
    }

    /// The emulator's answers to the program's queries since the last take (M33).
    pub fn take_replies(&mut self) -> Vec<u8> {
        self.term.take_replies()
    }

    pub fn row(&self, row: u16) -> String {
        let mut text = String::new();
        if let Some(cells) = self.rows().get(usize::from(row)) {
            for cell in cells.iter().filter(|c| c.width != 0) {
                if cell.text.is_empty() {
                    text.push(' ')
                } else {
                    text.push_str(&cell.text)
                }
            }
        }
        text.trim_end().to_string()
    }

    pub fn alternate_screen(&self) -> bool {
        self.term.alternate()
    }

    pub fn mouse_tracking(&self) -> bool {
        self.term.mouse_tracking()
    }

    /// The program gets the wheel: it took the mouse, or it is full screen and mode 1007
    /// turns the wheel into arrow keys.
    pub fn takes_wheel(&self) -> bool {
        self.mouse_tracking() || (self.alternate_screen() && self.term.mode(1007) == Some(true))
    }

    /// The bytes of a mouse event over a cell. Empty when the program did not ask for it.
    pub fn mouse(&self, event: Mouse, row: u16, col: u16) -> Vec<u8> {
        let at = (row.min(self.rows - 1), col.min(self.cols - 1));
        self.term.mouse(event, at, (self.rows, self.cols))
    }

    /// The bytes of a wheel turn over a cell. Negative `lines` is up.
    pub fn wheel(&self, lines: i32, row: u16, col: u16) -> Vec<u8> {
        let up = lines < 0;
        let step = if self.mouse_tracking() {
            let button = if up {
                MouseButton::WheelUp
            } else {
                MouseButton::WheelDown
            };
            self.mouse(
                Mouse {
                    action: MouseAction::Press,
                    button,
                    ctrl: false,
                    alt: false,
                },
                row,
                col,
            )
        } else if self.takes_wheel() {
            let lead = if self.term.mode(1) == Some(true) {
                "\x1bO"
            } else {
                "\x1b["
            };
            format!("{lead}{}", if up { 'A' } else { 'B' }).into_bytes()
        } else {
            Vec::new()
        };
        // One call is one gesture step. The cap keeps a bad client from flooding the PTY.
        step.repeat(lines.unsigned_abs().min(200) as usize)
    }

    /// Logical lines: carriage-return rewrites are already collapsed, and a
    /// soft-wrapped row is joined to the next instead of becoming its own line.
    pub fn logical_text(&self) -> String {
        self.term.logical_text(true)
    }

    pub fn cell(&self, row: u16, col: u16) -> Cell {
        self.cell_in(self.term.palette().as_ref(), false, row.into(), col)
    }

    fn cell_in(&self, palette: Option<&[[u8; 3]; 256]>, history: bool, row: u32, col: u16) -> Cell {
        let resolve = |color: ghostty::Color| match color {
            ghostty::Color::Default => frame::Color::Default,
            ghostty::Color::Rgb([red, green, blue]) => frame::Color::Rgb(red, green, blue),
            ghostty::Color::Palette(index) => {
                palette.map_or(frame::Color::Indexed(index), |palette| {
                    let [red, green, blue] = palette[usize::from(index)];
                    frame::Color::Rgb(red, green, blue)
                })
            }
        };
        let Some(cell) = self.term.cell(history, row, col) else {
            return Cell {
                text: String::new(),
                width: 1,
                attrs: frame::Attrs::default(),
                underline: "none".to_string(),
                fg: frame::Color::Default,
                bg: frame::Color::Default,
                underline_color: frame::Color::Default,
                link: None,
            };
        };
        let flag = |bit: u8| cell.flags & (1 << bit) != 0;
        Cell {
            text: cell.text,
            width: cell.width,
            attrs: frame::Attrs {
                bold: flag(0),
                italic: flag(1),
                dim: flag(2),
                blink: flag(3),
                inverse: flag(4),
                hidden: flag(5),
                strike: flag(6),
            },
            underline: match cell.underline {
                0 => "none",
                2 => "double",
                3 => "curly",
                4 => "dotted",
                5 => "dashed",
                _ => "single",
            }
            .to_string(),
            fg: resolve(cell.fg),
            bg: resolve(cell.bg),
            underline_color: resolve(cell.underline_color),
            link: cell.link,
        }
    }
}

fn blank_default(cell: &frame::WireCell) -> bool {
    cell.link.is_none()
        && cell.fg == frame::Color::Default
        && cell.bg == frame::Color::Default
        && cell.underline.style == "none"
        && cell.underline.color == frame::Color::Default
        && cell.attrs == frame::Attrs::default()
        && cell.width != 2
        && cell.text.chars().all(|ch| ch == ' ' || ch.is_control())
}

fn write_row(out: &mut String, row: &[frame::WireCell]) {
    let mut open: Option<String> = None;
    for run in frame::runs(row) {
        let Some(cell) = run.first() else {
            continue;
        };
        let url = cell
            .link
            .as_deref()
            .map(visible_chars)
            .filter(|url| !url.is_empty());
        if url.as_deref() != open.as_deref() {
            if open.is_some() {
                out.push_str("\x1b]8;;\x1b\\");
            }
            if let Some(url) = &url {
                out.push_str(&format!("\x1b]8;;{url}\x1b\\"));
            }
            open = url;
        }
        let styled = write_sgr(out, cell);
        for cell in run.iter() {
            push_cell(out, cell);
        }
        if styled {
            out.push_str("\x1b[0m");
        }
    }
    if open.is_some() {
        out.push_str("\x1b]8;;\x1b\\");
    }
}

fn visible_chars(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_control()).collect()
}

fn push_cell(out: &mut String, cell: &frame::WireCell) {
    if cell.width == 0 {
        return;
    }
    if cell.attrs.hidden {
        out.push(' ');
        return;
    }
    let start = out.len();
    for ch in cell.text.chars() {
        if !ch.is_control() {
            out.push(ch);
        }
    }
    if out.len() == start {
        out.push(' ');
    }
}

/// Writes one SGR for `cell` when it has a color or an attribute. Default colors
/// are left unset.
fn write_sgr(out: &mut String, cell: &frame::WireCell) -> bool {
    let mark = out.len();
    {
        let mut param = |part: &str| {
            if out.len() == mark {
                out.push_str("\x1b[");
            } else {
                out.push(';');
            }
            out.push_str(part);
        };
        if cell.attrs.bold {
            param("1");
        }
        if cell.attrs.dim {
            param("2");
        }
        if cell.attrs.italic {
            param("3");
        }
        if let Some(style) = match cell.underline.style.as_str() {
            "double" => Some("21"),
            "curly" => Some("4:3"),
            "dotted" => Some("4:4"),
            "dashed" => Some("4:5"),
            "single" => Some("4"),
            _ => None,
        } {
            param(style);
        }
        if cell.attrs.blink {
            param("5");
        }
        if cell.attrs.inverse {
            param("7");
        }
        if cell.attrs.hidden {
            param("8");
        }
        if cell.attrs.strike {
            param("9");
        }
        if let Some(color) = color_param("38", cell.fg) {
            param(&color);
        }
        if let Some(color) = color_param("48", cell.bg) {
            param(&color);
        }
        if cell.underline.style != "none" {
            if let Some(color) = color_param("58", cell.underline.color) {
                param(&color);
            }
        }
    }
    if out.len() > mark {
        out.push('m');
        true
    } else {
        false
    }
}

fn color_param(kind: &str, color: frame::Color) -> Option<String> {
    match color {
        frame::Color::Default => None,
        frame::Color::Indexed(index) => Some(format!("{kind};5;{index}")),
        frame::Color::Rgb(red, green, blue) => Some(format!("{kind};2;{red};{green};{blue}")),
    }
}
