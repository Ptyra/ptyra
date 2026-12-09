use ptyra::derived_text;

#[test]
fn derived_text_collapses_rewrites_and_soft_wrap() {
    let rewritten = derived_text(b"hello\rworld\n", 80, false).unwrap();
    assert_eq!(rewritten, "world");

    let wrapped = derived_text(b"abcdefgh", 4, false).unwrap();
    assert_eq!(wrapped, "abcdefgh");
}

#[test]
fn fullscreen_blocks_are_not_decoded() {
    assert_eq!(derived_text(b"secret", 80, true), None);
}
