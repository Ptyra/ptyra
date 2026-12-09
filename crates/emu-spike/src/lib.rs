//! Feeds the same bytes to each M1 emulator candidate.
//!
//! `vte` is a parser. The other two are emulators. `wezterm-term` is measured
//! separately in the spike notes: it is not published on crates.io.

pub mod probe;

use std::num::NonZeroU16;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

const ROWS: u16 = 8;
const COLS: u16 = 20;

pub struct Wide {
    pub first: String,
    pub first_wide: bool,
    pub spacer: bool,
    pub after: String,
}

pub struct Sample {
    pub cr_row: String,
    pub alt_while: bool,
    pub alt_text: String,
    pub alt_after: bool,
    pub primary_after: String,
    pub osc_row: String,
    pub wide: Wide,
}

pub fn sample_vt100() -> Sample {
    let mut parser = vt100::Parser::new(nonzero(ROWS), nonzero(COLS), 0);
    parser.process(b"hello\rworld");
    let cr_row = first_vt100_row(&parser);

    let mut parser = vt100::Parser::new(nonzero(ROWS), nonzero(COLS), 0);
    parser.process(b"\x1b[?1049hALT");
    let alt_while = parser.screen().alternate_screen();
    let alt_text = first_vt100_row(&parser);
    parser.process(b"\x1b[?1049l");
    let alt_after = parser.screen().alternate_screen();
    let primary_after = first_vt100_row(&parser);

    let mut parser = vt100::Parser::new(nonzero(ROWS), nonzero(COLS), 0);
    parser.process(b"\x1b]133;A\x07ready");
    let osc_row = first_vt100_row(&parser);

    let mut parser = vt100::Parser::new(nonzero(ROWS), nonzero(COLS), 0);
    parser.process("A你B".as_bytes());
    let screen = parser.screen();
    let wide = Wide {
        first: screen
            .cell(0, 1)
            .map(|c| c.contents().to_string())
            .unwrap_or_default(),
        first_wide: screen.cell(0, 1).is_some_and(|c| c.is_wide()),
        spacer: screen.cell(0, 2).is_some_and(|c| c.is_wide_continuation()),
        after: screen
            .cell(0, 3)
            .map(|c| c.contents().to_string())
            .unwrap_or_default(),
    };

    Sample {
        cr_row,
        alt_while,
        alt_text,
        alt_after,
        primary_after,
        osc_row,
        wide,
    }
}

pub fn sample_alacritty() -> Sample {
    let mut term = fresh_alacritty();
    feed(&mut term, b"hello\rworld");
    let cr_row = alacritty_row(&term);

    let mut term = fresh_alacritty();
    feed(&mut term, b"\x1b[?1049hALT");
    let alt_while = term
        .mode()
        .contains(alacritty_terminal::term::TermMode::ALT_SCREEN);
    let alt_text = alacritty_row(&term);
    feed(&mut term, b"\x1b[?1049l");
    let alt_after = term
        .mode()
        .contains(alacritty_terminal::term::TermMode::ALT_SCREEN);
    let primary_after = alacritty_row(&term);

    let mut term = fresh_alacritty();
    feed(&mut term, b"\x1b]133;A\x07ready");
    let osc_row = alacritty_row(&term);

    let mut term = fresh_alacritty();
    feed(&mut term, "A你B".as_bytes());
    let grid = term.grid();
    let cell = |col: usize| &grid[Line(0)][Column(col)];
    let wide = Wide {
        first: cell(1).c.to_string(),
        first_wide: cell(1).flags.contains(Flags::WIDE_CHAR),
        spacer: cell(2).flags.contains(Flags::WIDE_CHAR_SPACER),
        after: cell(3).c.to_string(),
    };

    Sample {
        cr_row,
        alt_while,
        alt_text,
        alt_after,
        primary_after,
        osc_row,
        wide,
    }
}

pub struct VteParse {
    pub printed: String,
    pub osc: Vec<String>,
}

pub fn emoji_vt100() -> Wide {
    let mut parser = vt100::Parser::new(nonzero(ROWS), nonzero(COLS), 0);
    parser.process("A😀B".as_bytes());
    let screen = parser.screen();
    Wide {
        first: screen
            .cell(0, 1)
            .map(|c| c.contents().to_string())
            .unwrap_or_default(),
        first_wide: screen.cell(0, 1).is_some_and(|c| c.is_wide()),
        spacer: screen.cell(0, 2).is_some_and(|c| c.is_wide_continuation()),
        after: screen
            .cell(0, 3)
            .map(|c| c.contents().to_string())
            .unwrap_or_default(),
    }
}

pub fn emoji_alacritty() -> Wide {
    let mut term = fresh_alacritty();
    feed(&mut term, "A😀B".as_bytes());
    let grid = term.grid();
    let cell = |col: usize| &grid[Line(0)][Column(col)];
    Wide {
        first: cell(1).c.to_string(),
        first_wide: cell(1).flags.contains(Flags::WIDE_CHAR),
        spacer: cell(2).flags.contains(Flags::WIDE_CHAR_SPACER),
        after: cell(3).c.to_string(),
    }
}

pub fn sample_vte() -> VteParse {
    let mut performer = VteDump::default();
    let mut parser = vte::Parser::new();
    parser.advance(&mut performer, b"\x1b]133;A\x07ready");
    VteParse {
        printed: performer.printed,
        osc: performer.osc,
    }
}

fn nonzero(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).unwrap()
}

fn first_vt100_row(parser: &vt100::Parser) -> String {
    parser
        .screen()
        .rows(0, COLS)
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_string()
}

fn fresh_alacritty() -> Term<VoidListener> {
    Term::new(
        Config::default(),
        &TermSize::new(COLS as usize, ROWS as usize),
        VoidListener,
    )
}

fn feed(term: &mut Term<VoidListener>, bytes: &[u8]) {
    let mut processor: Processor<StdSyncHandler> = Processor::new();
    processor.advance(term, bytes);
}

fn alacritty_row(term: &Term<VoidListener>) -> String {
    let grid = term.grid();
    let mut out = String::new();
    for col in 0..COLS as usize {
        let cell = &grid[Line(0)][Column(col)];
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        if cell.c != ' ' && cell.c != '\0' {
            out.push(cell.c);
            for extra in cell.zerowidth().into_iter().flatten() {
                out.push(*extra);
            }
        }
    }
    out
}

#[derive(Default)]
struct VteDump {
    printed: String,
    osc: Vec<String>,
}

impl vte::Perform for VteDump {
    fn print(&mut self, c: char) {
        self.printed.push(c);
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        let text = params
            .iter()
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .collect::<Vec<_>>()
            .join(";");
        self.osc.push(text);
    }
}
