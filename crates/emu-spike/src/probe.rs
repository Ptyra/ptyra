//! M32: one fixture suite, graded the same way for every emulator candidate.
//!
//! Each candidate implements `Probe`. A method returns `None` when the engine has no
//! such state or reply channel at all, which grades as `none`.

use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, Processor, Rgb, StdSyncHandler};

pub const ROWS: u16 = 8;
pub const COLS: u16 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    Pass,
    Fail,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    M1,
    Cell,
    Side,
}

/// One cell as the server would read it.
#[derive(Debug, Default)]
pub struct CellView {
    pub text: String,
    /// 0 for the spacer after a wide glyph.
    pub width: u8,
    /// `None`: the engine keeps no link. `Some(None)`: no link on this cell.
    pub link: Option<Option<String>>,
    /// `None`: the engine keeps no underline color. `Some(None)`: the default color.
    pub underline_color: Option<Option<[u8; 3]>>,
}

pub trait Probe {
    fn name(&self) -> &'static str;
    fn feed(&mut self, bytes: &[u8]);
    fn row(&self, row: u16) -> String;
    fn alternate(&self) -> bool;
    fn cell(&self, row: u16, col: u16) -> CellView;
    /// Bytes the engine wants written back to the program, drained.
    fn replies(&mut self) -> Option<Vec<u8>>;
    fn sync_active(&self) -> Option<bool>;
    /// OSC 9;4 (state, percent).
    fn progress(&self) -> Option<Option<(u8, u8)>>;
    /// OSC 22 pointer shape name.
    fn pointer_shape(&self) -> Option<Option<String>>;
}

pub struct Result {
    pub fixture: &'static str,
    pub group: Group,
    pub grade: Grade,
    pub note: String,
}

/// Runs every fixture, each on a fresh engine from `make`.
pub fn run(make: &dyn Fn() -> Box<dyn Probe>) -> Vec<Result> {
    let mut out = Vec::new();
    let mut add = |fixture, group, (grade, note): (Grade, String)| {
        out.push(Result {
            fixture,
            group,
            grade,
            note,
        })
    };

    add("m1 carriage return", Group::M1, {
        let mut probe = make();
        probe.feed(b"hello\rworld");
        check(probe.row(0) == "world", probe.row(0))
    });
    add("m1 alternate screen", Group::M1, {
        let mut probe = make();
        probe.feed(b"main\x1b[?1049h\x1b[HALT");
        let inside = probe.alternate() && probe.row(0) == "ALT";
        probe.feed(b"\x1b[?1049l");
        check(
            inside && !probe.alternate() && probe.row(0) == "main",
            probe.row(0),
        )
    });
    add("m1 osc 133 not in cells", Group::M1, {
        let mut probe = make();
        probe.feed(b"\x1b]133;A\x07ready");
        check(probe.row(0) == "ready", probe.row(0))
    });
    add("m1 wide glyph and spacer", Group::M1, cluster(make, "你"));

    add(
        "zwj emoji",
        Group::Cell,
        cluster(make, "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"),
    );
    add("flag", Group::Cell, cluster(make, "\u{1F1EF}\u{1F1F5}"));
    add(
        "skin tone",
        Group::Cell,
        cluster(make, "\u{1F44D}\u{1F3FD}"),
    );
    // M33: "Mode 2027 switches to cluster widths." Set it, then every cluster is one cell.
    add("mode 2027 cluster widths", Group::Cell, {
        let clusters = [
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
            "\u{1F1EF}\u{1F1F5}",
            "\u{1F44D}\u{1F3FD}",
        ];
        let graded: Vec<(Grade, String)> = clusters
            .iter()
            .map(|text| cluster_after(make, b"\x1b[?2027h", text))
            .collect();
        let mut probe = make();
        probe.feed(b"\x1b[?2027$p");
        let known = probe.replies().map(|reply| mode_report(&reply, 2027).0);
        if graded.iter().all(|(grade, _)| *grade == Grade::Pass) {
            (Grade::Pass, String::new())
        } else if known != Some(Grade::Pass) {
            (Grade::None, "mode 2027 not recognized".into())
        } else {
            let notes: Vec<String> = graded.into_iter().map(|(_, note)| note).collect();
            (Grade::Fail, notes.join(" | "))
        }
    });
    add("osc 8 link", Group::Cell, {
        let mut probe = make();
        probe.feed(b"\x1b]8;;https://x.test\x1b\\L\x1b]8;;\x1b\\M");
        let (link, after) = (probe.cell(0, 0).link, probe.cell(0, 1).link);
        match (link, after) {
            (None, _) => (Grade::None, "no link field".into()),
            (Some(Some(uri)), Some(None)) if uri == "https://x.test" => (Grade::Pass, uri),
            other => (Grade::Fail, format!("{other:?}")),
        }
    });
    add("sgr 58 underline color", Group::Cell, {
        let mut probe = make();
        probe.feed(b"\x1b[4;58;2;10;20;30mU");
        match probe.cell(0, 0).underline_color {
            None => (Grade::None, "no underline color field".into()),
            Some(Some([10, 20, 30])) => (Grade::Pass, String::new()),
            other => (Grade::Fail, format!("{other:?}")),
        }
    });
    add("sgr 59 resets it", Group::Cell, {
        let mut probe = make();
        probe.feed(b"\x1b[4;58;2;10;20;30mU\x1b[59mV");
        match probe.cell(0, 1).underline_color {
            None => (Grade::None, "no underline color field".into()),
            Some(None) => (Grade::Pass, String::new()),
            other => (Grade::Fail, format!("{other:?}")),
        }
    });

    add("mode 2026 sync", Group::Side, {
        let mut probe = make();
        probe.feed(b"\x1b[?2026hX");
        match probe.sync_active() {
            None => (Grade::None, "no sync state".into()),
            Some(true) => {
                probe.feed(b"\x1b[?2026l");
                check(probe.sync_active() == Some(false), "did not end".into())
            }
            Some(false) => (Grade::Fail, "not active after set".into()),
        }
    });
    add("osc 9;4 progress", Group::Side, {
        let mut probe = make();
        probe.feed(b"\x1b]9;4;1;50\x07");
        match probe.progress() {
            None => (Grade::None, "no progress state".into()),
            Some(Some((1, 50))) => (Grade::Pass, String::new()),
            other => (Grade::Fail, format!("{other:?}")),
        }
    });
    add("osc 10 11 12 queries", Group::Side, {
        let mut probe = make();
        probe.feed(b"\x1b]10;?\x07\x1b]11;?\x07\x1b]12;?\x07");
        match probe.replies() {
            None => (Grade::None, "no reply channel".into()),
            Some(reply) => {
                let text = String::from_utf8_lossy(&reply).into_owned();
                let answered = ["]10;rgb:", "]11;rgb:", "]12;rgb:"]
                    .iter()
                    .filter(|want| text.contains(*want))
                    .count();
                match answered {
                    0 => (Grade::None, "no answer".into()),
                    3 => (Grade::Pass, text),
                    _ => (Grade::Fail, text),
                }
            }
        }
    });
    add("mode 2031 and dsr 996", Group::Side, {
        let mut probe = make();
        probe.feed(b"\x1b[?2031h\x1b[?2031$p\x1b[?996n");
        match probe.replies() {
            None => (Grade::None, "no reply channel".into()),
            Some(reply) => {
                let text = String::from_utf8_lossy(&reply).into_owned();
                let mode = text.contains("\x1b[?2031;1$y");
                let dsr = text.contains("\x1b[?997;1n") || text.contains("\x1b[?997;2n");
                match (mode, dsr) {
                    (true, true) => (Grade::Pass, text),
                    (false, false) => (Grade::None, format!("{text:?}")),
                    _ => (Grade::Fail, format!("{text:?}")),
                }
            }
        }
    });
    add("osc 22 pointer shape", Group::Side, {
        let mut probe = make();
        probe.feed(b"\x1b]22;pointer\x07");
        match probe.pointer_shape() {
            None => (Grade::None, "no pointer state".into()),
            Some(Some(shape)) if shape == "pointer" => (Grade::Pass, shape),
            other => (Grade::Fail, format!("{other:?}")),
        }
    });
    add("kitty keyboard flags", Group::Side, {
        let mut probe = make();
        probe.feed(b"\x1b[>1u\x1b[?u");
        let pushed = probe.replies();
        probe.feed(b"\x1b[<u\x1b[?u");
        match (pushed, probe.replies()) {
            (None, _) | (_, None) => (Grade::None, "no reply channel".into()),
            (Some(pushed), Some(popped)) => {
                let (pushed, popped) = (
                    String::from_utf8_lossy(&pushed).into_owned(),
                    String::from_utf8_lossy(&popped).into_owned(),
                );
                if pushed.is_empty() && popped.is_empty() {
                    (Grade::None, "no answer".into())
                } else {
                    check(
                        pushed == "\x1b[?1u" && popped == "\x1b[?0u",
                        format!("{pushed:?} {popped:?}"),
                    )
                }
            }
        }
    });
    out
}

fn check(ok: bool, note: String) -> (Grade, String) {
    if ok {
        (Grade::Pass, String::new())
    } else {
        (Grade::Fail, note)
    }
}

/// `A<cluster>B`: the cluster is one width-2 cell, then a spacer, then `B`.
fn cluster(make: &dyn Fn() -> Box<dyn Probe>, text: &str) -> (Grade, String) {
    cluster_after(make, b"", text)
}

fn cluster_after(make: &dyn Fn() -> Box<dyn Probe>, setup: &[u8], text: &str) -> (Grade, String) {
    let mut probe = make();
    probe.feed(setup);
    probe.feed(format!("A{text}B").as_bytes());
    let (first, spacer, after) = (probe.cell(0, 1), probe.cell(0, 2), probe.cell(0, 3));
    check(
        first.text == text && first.width == 2 && spacer.width == 0 && after.text == "B",
        format!(
            "{:?}/{} {:?}/{} {:?}",
            first.text, first.width, spacer.text, spacer.width, after.text
        ),
    )
}

/// DECRPM: 0 is unrecognized, anything else is a known mode.
fn mode_report(reply: &[u8], mode: u16) -> (Grade, String) {
    let text = String::from_utf8_lossy(reply).into_owned();
    let prefix = format!("\x1b[?{mode};");
    match text
        .find(&prefix)
        .and_then(|at| text[at + prefix.len()..].chars().next())
    {
        None => (Grade::None, format!("{text:?}")),
        Some('0') => (Grade::None, "reported unrecognized".into()),
        Some('1'..='4') => (Grade::Pass, text),
        Some(_) => (Grade::Fail, text),
    }
}

pub struct Vt100(vt100::Parser);

impl Vt100 {
    pub fn boxed() -> Box<dyn Probe> {
        let size = |n| std::num::NonZeroU16::new(n).expect("size");
        Box::new(Self(vt100::Parser::new(size(ROWS), size(COLS), 0)))
    }
}

impl Probe for Vt100 {
    fn name(&self) -> &'static str {
        "vt100 0.18.1"
    }
    fn feed(&mut self, bytes: &[u8]) {
        self.0.process(bytes);
    }
    fn row(&self, row: u16) -> String {
        let rows: Vec<String> = self.0.screen().rows(0, COLS).collect();
        rows.get(usize::from(row))
            .map(|text| text.trim_end().to_string())
            .unwrap_or_default()
    }
    fn alternate(&self) -> bool {
        self.0.screen().alternate_screen()
    }
    fn cell(&self, row: u16, col: u16) -> CellView {
        let Some(cell) = self.0.screen().cell(row, col) else {
            return CellView::default();
        };
        CellView {
            text: cell.contents().to_string(),
            width: if cell.is_wide_continuation() {
                0
            } else if cell.is_wide() {
                2
            } else {
                1
            },
            link: None,
            underline_color: None,
        }
    }
    fn replies(&mut self) -> Option<Vec<u8>> {
        None
    }
    fn sync_active(&self) -> Option<bool> {
        None
    }
    fn progress(&self) -> Option<Option<(u8, u8)>> {
        None
    }
    fn pointer_shape(&self) -> Option<Option<String>> {
        None
    }
}

#[derive(Clone, Default)]
pub struct Replies(Arc<Mutex<Vec<u8>>>);

impl EventListener for Replies {
    fn send_event(&self, event: Event) {
        let text = match event {
            Event::PtyWrite(text) => text,
            // The embedder answers from its palette. The engine formats the reply.
            Event::ColorRequest(_, format) => format(Rgb { r: 1, g: 2, b: 3 }),
            _ => return,
        };
        self.0.lock().expect("replies").extend(text.into_bytes());
    }
}

pub struct Alacritty {
    term: Term<Replies>,
    processor: Processor<StdSyncHandler>,
    replies: Replies,
}

impl Alacritty {
    pub fn boxed() -> Box<dyn Probe> {
        let replies = Replies::default();
        let config = Config {
            kitty_keyboard: true,
            ..Config::default()
        };
        let size = TermSize::new(usize::from(COLS), usize::from(ROWS));
        Box::new(Self {
            term: Term::new(config, &size, replies.clone()),
            processor: Processor::new(),
            replies,
        })
    }
}

impl Probe for Alacritty {
    fn name(&self) -> &'static str {
        "alacritty_terminal 0.26.0"
    }
    fn feed(&mut self, bytes: &[u8]) {
        self.processor.advance(&mut self.term, bytes);
    }
    fn row(&self, row: u16) -> String {
        let mut out = String::new();
        for col in 0..COLS {
            let cell = self.cell(row, col);
            if cell.width != 0 {
                out.push_str(&cell.text);
            }
        }
        out.trim_end().to_string()
    }
    fn alternate(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }
    fn cell(&self, row: u16, col: u16) -> CellView {
        let cell = &self.term.grid()[Line(i32::from(row))][Column(usize::from(col))];
        let mut text = if cell.c == '\0' {
            " ".to_string()
        } else {
            cell.c.to_string()
        };
        for extra in cell.zerowidth().into_iter().flatten() {
            text.push(*extra);
        }
        let width = if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            0
        } else if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        // ponytail: only truecolor underlines are read; the fixtures use SGR 58;2.
        let underline_color = cell.underline_color().map(|color| match color {
            Color::Spec(rgb) => [rgb.r, rgb.g, rgb.b],
            _ => [0, 0, 0],
        });
        CellView {
            text,
            width,
            link: Some(cell.hyperlink().map(|link| link.uri().to_string())),
            underline_color: Some(underline_color),
        }
    }
    fn replies(&mut self) -> Option<Vec<u8>> {
        Some(std::mem::take(
            &mut *self.replies.0.lock().expect("replies"),
        ))
    }
    fn sync_active(&self) -> Option<bool> {
        Some(self.processor.sync_timeout().sync_timeout().is_some())
    }
    fn progress(&self) -> Option<Option<(u8, u8)>> {
        None
    }
    fn pointer_shape(&self) -> Option<Option<String>> {
        None
    }
}

#[cfg(feature = "ghostty")]
pub use ghostty::Ghostty;

#[cfg(feature = "ghostty")]
mod ghostty {
    use super::{CellView, Probe};
    use std::ffi::c_void;

    extern "C" {
        fn shim_new(cols: u16, rows: u16) -> *mut c_void;
        fn shim_free(shim: *mut c_void);
        fn shim_feed(shim: *mut c_void, bytes: *const u8, len: usize);
        fn shim_replies(shim: *mut c_void, out: *mut u8, cap: usize) -> usize;
        fn shim_alternate(shim: *mut c_void) -> bool;
        fn shim_mode(shim: *mut c_void, mode: u16) -> i32;
        fn shim_mouse_shape(shim: *mut c_void) -> i32;
        fn shim_track_row(shim: *mut c_void, row: u16, bytes: *const u8, len: usize) -> i32;
        fn shim_status(shim: *mut c_void, state: *mut i32, progress: *mut i32);
        #[allow(clippy::too_many_arguments)]
        fn shim_cell(
            shim: *mut c_void,
            row: u16,
            col: u16,
            cps: *mut u32,
            cap: usize,
            width: *mut i32,
            link: *mut u8,
            link_cap: usize,
            link_len: *mut usize,
            ul_tag: *mut i32,
            ul_rgb: *mut u8,
        ) -> i32;
    }

    /// `GHOSTTY_MOUSE_SHAPE_POINTER` and `GHOSTTY_TERMINAL_PROGRESS_STATE_SET`.
    const SHAPE_POINTER: i32 = 3;
    const STATE_SET: i32 = 1;

    pub struct Ghostty(*mut c_void);

    impl Ghostty {
        pub fn boxed() -> Box<dyn Probe> {
            Box::new(Self::new())
        }
    }

    impl Ghostty {
        /// The row a tracked cell at `row` is on after `bytes`, or -1 once it left the screen.
        pub fn track_row(&mut self, row: u16, bytes: &[u8]) -> i32 {
            unsafe { shim_track_row(self.0, row, bytes.as_ptr(), bytes.len()) }
        }

        pub fn new() -> Self {
            let shim = unsafe { shim_new(super::COLS, super::ROWS) };
            assert!(!shim.is_null(), "ghostty_terminal_new failed");
            Self(shim)
        }
    }

    impl Default for Ghostty {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Drop for Ghostty {
        fn drop(&mut self) {
            unsafe { shim_free(self.0) }
        }
    }

    impl Probe for Ghostty {
        fn name(&self) -> &'static str {
            "libghostty-vt vt-1.0.2"
        }
        fn feed(&mut self, bytes: &[u8]) {
            unsafe { shim_feed(self.0, bytes.as_ptr(), bytes.len()) }
        }
        fn row(&self, row: u16) -> String {
            let mut out = String::new();
            for col in 0..super::COLS {
                let cell = self.cell(row, col);
                if cell.width != 0 {
                    out.push_str(if cell.text.is_empty() {
                        " "
                    } else {
                        &cell.text
                    });
                }
            }
            out.trim_end().to_string()
        }
        fn alternate(&self) -> bool {
            unsafe { shim_alternate(self.0) }
        }
        fn cell(&self, row: u16, col: u16) -> CellView {
            let mut cps = [0u32; 16];
            let mut link = [0u8; 256];
            let (mut width, mut link_len, mut ul_tag, mut rgb) = (1, 0usize, 0, [0u8; 3]);
            let count = unsafe {
                shim_cell(
                    self.0,
                    row,
                    col,
                    cps.as_mut_ptr(),
                    cps.len(),
                    &mut width,
                    link.as_mut_ptr(),
                    link.len(),
                    &mut link_len,
                    &mut ul_tag,
                    rgb.as_mut_ptr(),
                )
            };
            let text = cps[..usize::try_from(count).unwrap_or(0)]
                .iter()
                .filter_map(|cp| char::from_u32(*cp))
                .collect();
            let link = (link_len > 0)
                .then(|| String::from_utf8_lossy(&link[..link_len.min(link.len())]).into_owned());
            CellView {
                text,
                width: u8::try_from(width).unwrap_or(1),
                link: Some(link),
                // Tag 2 is `GHOSTTY_STYLE_COLOR_RGB`; 0 is none.
                underline_color: Some((ul_tag == 2).then_some(rgb)),
            }
        }
        fn replies(&mut self) -> Option<Vec<u8>> {
            let mut out = vec![0u8; 4096];
            let len = unsafe { shim_replies(self.0, out.as_mut_ptr(), out.len()) };
            out.truncate(len);
            Some(out)
        }
        fn sync_active(&self) -> Option<bool> {
            match unsafe { shim_mode(self.0, 2026) } {
                -1 => None,
                on => Some(on == 1),
            }
        }
        fn progress(&self) -> Option<Option<(u8, u8)>> {
            let (mut state, mut progress) = (-1, 0);
            unsafe { shim_status(self.0, &mut state, &mut progress) };
            Some((state == STATE_SET).then(|| (1, u8::try_from(progress).unwrap_or(0))))
        }
        fn pointer_shape(&self) -> Option<Option<String>> {
            match unsafe { shim_mouse_shape(self.0) } {
                -1 => None,
                SHAPE_POINTER => Some(Some("pointer".to_string())),
                other => Some(Some(format!("shape {other}"))),
            }
        }
    }
}
