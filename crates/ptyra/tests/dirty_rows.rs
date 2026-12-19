//! The grid row cache rebuilds only dirty rows. These are the changes that touch
//! rows without new text in them.

fn text(s: &ptyra::Screen, row: usize) -> String {
    s.grid_screen("p").rows[row]
        .iter()
        .map(|c| c.text.as_str())
        .collect::<String>()
        .trim_end()
        .to_string()
}

#[test]
fn palette_change_repaints_rows() {
    let mut s = ptyra::Screen::new(24, 80);
    s.feed(b"\x1b[31mX\x1b[0m");
    let before = s.grid_screen("p").rows[0][0].fg;
    s.feed(b"\x1b]4;1;rgb:00/ff/00\x1b\\");
    let after = s.grid_screen("p").rows[0][0].fg;
    assert_ne!(
        before, after,
        "palette change kept the old color: {before:?}"
    );
    assert_eq!(after, ptyra::frame::Color::Rgb(0, 255, 0));
}

#[test]
fn alternate_screen_round_trip_repaints_rows() {
    let mut s = ptyra::Screen::new(24, 80);
    s.feed(b"primary-text");
    assert_eq!(text(&s, 0), "primary-text");
    s.feed(b"\x1b[?1049h\x1b[Halt-text");
    assert_eq!(text(&s, 0), "alt-text");
    s.feed(b"\x1b[?1049l");
    assert_eq!(text(&s, 0), "primary-text");
}
