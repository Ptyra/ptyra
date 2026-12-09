use ptyra::Screen;

#[test]
fn raw_log_keeps_osc_133_and_the_row_shows_the_text() {
    let mut screen = Screen::new(8, 20);
    let bytes = b"\x1b]133;A\x07ready";
    screen.feed(bytes);
    assert_eq!(screen.raw(), bytes);
    assert_eq!(screen.row(0), "ready");
}

#[test]
fn row_returns_that_row() {
    let mut screen = Screen::new(8, 20);
    screen.feed(b"one\r\ntwo");
    assert_eq!(screen.row(0), "one");
    assert_eq!(screen.row(1), "two");
}

#[test]
fn carriage_return_collapses_to_the_visible_line() {
    let mut screen = Screen::new(8, 20);
    screen.feed(b"hello\rworld");
    assert_eq!(screen.row(0), "world");
}

#[test]
fn alternate_screen_is_tracked_and_primary_returns() {
    let mut screen = Screen::new(8, 20);
    screen.feed(b"\x1b[?1049hALT");
    assert!(screen.alternate_screen());
    assert_eq!(screen.row(0), "ALT");
    screen.feed(b"\x1b[?1049l");
    assert!(!screen.alternate_screen());
    assert_eq!(screen.row(0), "");
}

#[test]
fn wide_glyph_owns_the_next_column() {
    let mut screen = Screen::new(8, 20);
    screen.feed("A你B".as_bytes());
    let wide = screen.cell(0, 1);
    let spacer = screen.cell(0, 2);
    let after = screen.cell(0, 3);
    assert_eq!(wide.text, "你");
    assert_eq!(wide.width, 2);
    assert_eq!(spacer.width, 0);
    assert_eq!(after.text, "B");
    assert_eq!(after.width, 1);
}
