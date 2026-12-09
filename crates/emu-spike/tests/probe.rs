use emu_spike::{emoji_alacritty, emoji_vt100, sample_alacritty, sample_vt100, sample_vte};

#[test]
fn vt100_handles_the_four_fixtures() {
    let sample = sample_vt100();
    assert_eq!(sample.cr_row, "world", "carriage return");
    assert!(sample.alt_while, "entered the alternate screen");
    assert_eq!(sample.alt_text, "ALT");
    assert!(!sample.alt_after, "left the alternate screen");
    assert_eq!(
        sample.primary_after, "",
        "primary screen restored empty: {:?}",
        sample.primary_after
    );
    assert_eq!(
        sample.osc_row, "ready",
        "OSC 133 stayed out of the cells: {:?}",
        sample.osc_row
    );
    assert_eq!(sample.wide.first, "你");
    assert!(sample.wide.first_wide);
    assert!(sample.wide.spacer);
    assert_eq!(sample.wide.after, "B");
}

#[test]
fn alacritty_handles_the_four_fixtures() {
    let sample = sample_alacritty();
    assert_eq!(sample.cr_row, "world", "carriage return");
    assert!(sample.alt_while, "entered the alternate screen");
    assert_eq!(sample.alt_text, "ALT");
    assert!(!sample.alt_after, "left the alternate screen");
    assert_eq!(
        sample.primary_after, "",
        "primary screen restored empty: {:?}",
        sample.primary_after
    );
    assert_eq!(
        sample.osc_row, "ready",
        "OSC 133 stayed out of the cells: {:?}",
        sample.osc_row
    );
    assert_eq!(sample.wide.first, "你");
    assert!(sample.wide.first_wide, "wide flag");
    assert!(sample.wide.spacer, "spacer cell");
    assert_eq!(sample.wide.after, "B");
}

#[test]
fn emoji_is_one_wide_cell_then_a_spacer() {
    for (name, wide) in [("vt100", emoji_vt100()), ("alacritty", emoji_alacritty())] {
        assert_eq!(wide.first, "😀", "{name}");
        assert!(wide.first_wide, "{name} wide flag");
        assert!(wide.spacer, "{name} spacer");
        assert_eq!(wide.after, "B", "{name}");
    }
}

#[test]
fn vte_parses_osc_and_text_and_has_no_screen() {
    let parsed = sample_vte();
    assert_eq!(parsed.printed, "ready");
    assert_eq!(parsed.osc, vec!["133;A".to_string()]);
}
