//! M32: 100 MB of mixed text and SGR through each candidate, in 64 KiB reads.
//! Run with `cargo run --release -p emu-spike --bin throughput`.

use std::time::Instant;

use emu_spike::probe::{Alacritty, Probe, Vt100};

const TOTAL: usize = 100 * 1024 * 1024;

/// Deterministic lines: words, wide glyphs, SGR colors and resets, and CRLF.
fn input() -> Vec<u8> {
    let parts: [&[u8]; 8] = [
        b"the quick brown fox ",
        b"\x1b[1;31merror\x1b[0m ",
        b"\x1b[38;2;10;200;30mtruecolor\x1b[39m ",
        "你好 ".as_bytes(),
        b"\x1b[4munder\x1b[24m ",
        b"path/to/file.rs:42:7 ",
        b"\x1b[38;5;208mindexed\x1b[0m ",
        b"\r\n",
    ];
    let mut out = Vec::with_capacity(TOTAL + 64);
    let mut seed = 7u32;
    while out.len() < TOTAL {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        out.extend_from_slice(parts[(seed >> 16) as usize % parts.len()]);
    }
    out.truncate(TOTAL);
    out
}

fn main() {
    let bytes = input();
    type Make = fn() -> Box<dyn Probe>;
    #[allow(unused_mut)]
    let mut candidates: Vec<(&str, Make)> = vec![
        ("vt100", Vt100::boxed),
        ("alacritty_terminal", Alacritty::boxed),
    ];
    #[cfg(feature = "ghostty")]
    candidates.push(("libghostty-vt", emu_spike::probe::Ghostty::boxed));
    for (name, make) in candidates {
        let mut probe = make();
        let start = Instant::now();
        for chunk in bytes.chunks(64 * 1024) {
            probe.feed(chunk);
        }
        let secs = start.elapsed().as_secs_f64();
        println!("{name:20} {:8.1} MB/s  ({secs:.2} s)", 100.0 / secs);
    }
}
