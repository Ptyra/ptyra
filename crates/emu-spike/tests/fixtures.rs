//! M32: the fixture table for every candidate. Run with `--nocapture` to see it.

use emu_spike::probe::{self, Grade, Group, Probe};

fn table(make: &dyn Fn() -> Box<dyn Probe>) -> Vec<probe::Result> {
    let name = make().name();
    let results = probe::run(make);
    for result in &results {
        println!(
            "{name:28} {:5} {:28} {:5} {}",
            format!("{:?}", result.group),
            result.fixture,
            format!("{:?}", result.grade),
            result.note.escape_debug()
        );
    }
    results
}

fn assert_m1(results: &[probe::Result]) {
    for result in results.iter().filter(|result| result.group == Group::M1) {
        assert_eq!(
            result.grade,
            Grade::Pass,
            "{} {}",
            result.fixture,
            result.note
        );
    }
}

#[test]
fn vt100_fixtures() {
    assert_m1(&table(&probe::Vt100::boxed));
}

#[test]
fn alacritty_fixtures() {
    assert_m1(&table(&probe::Alacritty::boxed));
}

#[cfg(feature = "ghostty")]
#[test]
fn ghostty_fixtures() {
    assert_m1(&table(&probe::Ghostty::boxed));
}

/// Rule 4: libghostty-vt has no scroll callback, but a tracked cell follows the scroll,
/// which is what the M30 image anchor needs.
#[cfg(feature = "ghostty")]
#[test]
fn a_tracked_ghostty_cell_follows_the_scroll() {
    let rows = probe::ROWS;
    let mut ghostty = probe::Ghostty::new();
    // Cursor to the last row, then one line feed scrolls the screen by one.
    let bottom = format!("\x1b[{rows};1H");
    let mut feed = bottom.clone().into_bytes();
    feed.push(b'\n');
    assert_eq!(ghostty.track_row(2, &feed), 1);
    let mut far = bottom.into_bytes();
    far.extend(std::iter::repeat_n(b'\n', usize::from(rows)));
    assert_eq!(
        ghostty.track_row(2, &far),
        -1,
        "scrolled off the active area"
    );
}
