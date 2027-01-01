use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use ptyra::{Bus, Grid, KeyResult, Layout, Log, PtyPane, Stream, Wait};

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m13-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn pane_id(response: &str) -> String {
    response
        .split("\"id\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_string()
}

#[test]
fn pane_close_aborts_live_blocks_and_wakes_the_waiter() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    let (created, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"pane.create","params":{}}"#,
        false,
        false,
    );
    let other = pane_id(&created);

    bus.feed(&pane, b"\x1b]133;A\x07\x1b]133;B\x07");
    let start = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"occupant.start","params":{{"pane":"{pane}","name":"codex","command":"sleep 30","timeout":60000}}}}"#
    );
    let Wait::Pending(pending) = bus.start_wait(&start, false, false).unwrap().unwrap() else {
        panic!("occupant start waits");
    };
    bus.call(
        r#"{"jsonrpc":"2.0","id":3,"method":"occupant.report_state","params":{"name":"codex","state":"working"}}"#,
        false,
        false,
    );
    assert!(bus.poll_wait(&pending, false, false).is_some());

    let _ = bus.handle_key_on(&pane, "echo", false, false);
    let _ = bus.handle_key_on(&pane, "\r", false, false);
    bus.feed(
        &pane,
        b"\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07\x1b]133;B\x07",
    );
    let _ = bus.handle_key_on(&pane, "cat", false, false);
    let _ = bus.handle_key_on(&pane, "\r", false, false);
    bus.feed(&pane, b"\x1b]133;C\x07");

    let (ask, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":4,"method":"ask.open","params":{{"pane":"{pane}","prompt":"ship?","occupant":"codex"}}}}"#
        ),
        false,
        false,
    );
    assert!(ask.contains("ship?"), "{ask}");

    let wait = format!(
        r#"{{"jsonrpc":"2.0","id":5,"method":"pane.wait_for","params":{{"pane":"{pane}","until":"block","block_id":"2","timeout":60000}}}}"#
    );
    let Wait::Pending(waiter) = bus.start_wait(&wait, false, false).unwrap().unwrap() else {
        panic!("block wait stays pending while the command runs");
    };

    let (closed, bytes) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":6,"method":"pane.close","params":{{"pane":"{pane}"}}}}"#
        ),
        false,
        false,
    );
    assert!(bytes.is_empty());
    assert!(!closed.contains("error"), "{closed}");

    let (blocks, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":7,"method":"block.list","params":{{"pane":"{pane}"}}}}"#
        ),
        false,
        false,
    );
    assert!(blocks.contains("\"state\":\"finished\""), "{blocks}");
    assert!(blocks.contains("\"state\":\"aborted\""), "{blocks}");

    let (asks, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":8,"method":"ask.list","params":{}}"#,
        false,
        false,
    );
    assert!(asks.contains("cancelled"), "{asks}");
    assert!(!asks.contains("\"state\":\"open\""), "{asks}");

    let (occupants, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":9,"method":"occupant.list","params":{}}"#,
        false,
        false,
    );
    assert!(!occupants.contains("codex"), "{occupants}");

    let woken = bus.poll_wait(&waiter, false, false).expect("waiter wakes");
    assert!(
        woken.contains("closed") || woken.contains("aborted"),
        "{woken}"
    );

    let (listed, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":10,"method":"pane.list","params":{}}"#,
        false,
        false,
    );
    assert!(!listed.contains(&format!("\"id\":\"{pane}\"")), "{listed}");
    assert!(listed.contains(&format!("\"id\":\"{other}\"")), "{listed}");
}

#[test]
fn stop_hangs_up_the_child_and_the_next_start_does_not_respawn_it() {
    let dir = scratch("stop");
    let mut log = Log::create(&dir, 8);
    let finished = log.begin_block();
    log.append(Stream::Out, b"done");
    log.finish_block(&finished, Some(0));
    let running = log.begin_block();
    log.append(Stream::Out, b"partial");

    let layout = Layout::open("zsh", "/tmp/term.sock", None, true);
    let pane = layout.pane().to_string();
    let workspace = layout.workspace().to_string();
    layout.save(&dir.join("layout.json")).unwrap();

    let marker = dir.join("hup");
    let ready = dir.join("ready");
    // `wait` is interrupted by a trapped signal at once. A foreground `sleep` would defer
    // the trap until it exits, and a hangup sent before `sleep` existed would miss it.
    let script = format!(
        "trap 'echo hup > {}' HUP; sleep 60 & echo ready > {}; wait",
        marker.display(),
        ready.display()
    );
    let pty = PtyPane::spawn(8, 40, &script);
    let pid = pty.pid();
    let started = Instant::now();
    // 30 s is the ceiling for "never" on a heavily loaded machine. A healthy run takes ms.
    while !ready.exists() && started.elapsed() < Duration::from_secs(30) {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(ready.exists(), "shell did not start");
    pty.hangup();

    let started = Instant::now();
    while !marker.exists() && started.elapsed() < Duration::from_secs(30) {
        thread::sleep(Duration::from_millis(20));
    }
    if !marker.exists() {
        let _ = Command::new("kill")
            .args(["-9", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    let note = fs::read_to_string(&marker).unwrap_or_default();
    assert!(
        note.contains("hup"),
        "child did not record SIGHUP: note={note:?} ready={} pid={pid} alive={}",
        ready.exists(),
        alive(pid)
    );
    assert!(!alive(pid));

    let log = Log::open(&dir);
    assert_eq!(log.block(&finished).unwrap().state, "finished");
    assert_eq!(log.read_output(&finished).as_deref(), Some(&b"done"[..]));
    assert_eq!(log.block(&running).unwrap().state, "aborted");

    let loaded = Layout::load(&dir.join("layout.json")).unwrap();
    assert_eq!(loaded.pane(), pane);
    assert_eq!(loaded.workspace(), workspace);
    assert!(!alive(pid));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn one_client_leaving_does_not_close_panes_or_hang_up_the_child() {
    let dir = scratch("disc");
    let marker = dir.join("hup");
    let script = format!("trap 'echo hup > {}' HUP; sleep 60", marker.display());
    let pty = PtyPane::spawn(8, 40, &script);
    let pid = pty.pid();

    let mut bus = Bus::open();
    let pane = bus.primary().to_string();
    let (created, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":1,"method":"pane.create","params":{}}"#,
        false,
        false,
    );
    let other = pane_id(&created);
    bus.disconnect_client();

    let (listed, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"pane.list","params":{}}"#,
        false,
        false,
    );
    assert!(listed.contains(&format!("\"id\":\"{pane}\"")), "{listed}");
    assert!(listed.contains(&format!("\"id\":\"{other}\"")), "{listed}");
    assert!(!marker.exists());
    assert!(alive(pid));

    let _ = Command::new("kill")
        .args(["-9", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    drop(pty);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_submit_retry_after_a_crash_returns_the_saved_row() {
    let dir = scratch("retry");
    let id;
    {
        let mut log = Log::create(&dir, 8);
        id = log.begin_block();
        assert!(matches!(log.submit_keyed("k1", "ls"), KeyResult::Wrote(_)));
        log.append(Stream::Out, b"ok");
        log.finish_block(&id, Some(0));
    }
    let mut log = Log::open(&dir);
    let before = log.in_len();
    assert_eq!(log.submit_keyed("k1", "ls"), KeyResult::Replay(id.clone()));
    assert_eq!(log.in_len(), before);
    assert_eq!(log.block(&id).unwrap().state, "finished");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_flood_coalesces_and_the_log_and_derived_text_are_capped() {
    let mut grid = Grid::open("p1");
    let id = grid
        .hello(
            r#"{"proto":1,"principal":"native","token":null,"caps":[]}"#,
            Some(1),
        )
        .unwrap()
        .connection_id;
    for seq in 1..=40 {
        grid.paint(&id, seq, 0, "x");
    }
    let frame = grid.flush(&id, 0).unwrap();
    assert_eq!(frame.text, "x");
    assert!(grid.flush(&id, 0).is_none());

    let dir = scratch("flood");
    let mut log = Log::create(&dir, 8);
    log.set_cap(16);
    log.append(Stream::Out, &[b'a'; 100]);
    let stored: u64 = log
        .chunks(Stream::Out)
        .iter()
        .map(|chunk| chunk.raw_len)
        .sum();
    assert!(stored <= 16);
    assert!(stored > 0);
    let last = log.chunks(Stream::Out).last().unwrap();
    let tail = log.read(Stream::Out, last.raw_off, last.raw_off + last.raw_len);
    assert!(tail.iter().all(|byte| *byte == b'a'));

    let mut big = b"HEAD".to_vec();
    big.extend(std::iter::repeat_n(b'x', 20_000));
    big.extend_from_slice(b"TAIL");
    let text = ptyra::derived_text(&big, 80, false).unwrap();
    assert!(!text.contains("TAIL"));
    assert!(!text.is_empty());
    assert_eq!(ptyra::derived_text(&big, 80, true), None);
    let _ = fs::remove_dir_all(&dir);
}

#[path = "support/temp.rs"]
mod temp;

/// A terminal that will not open is an error the server can mark `aborted`, not a crash.
#[test]
fn a_terminal_that_will_not_open_is_an_error() {
    if std::env::var_os("PTYRA_TEST_FULL").is_some() {
        let _full: Vec<_> = (0..64)
            .map_while(|_| fs::File::open("/dev/null").ok())
            .collect();
        let cmd = portable_pty::CommandBuilder::new("/bin/sh");
        assert!(PtyPane::start(24, 80, cmd).is_err());
        return;
    }
    // A process of its own, so the other tests keep their files.
    let out = Command::new("/bin/sh")
        .args(["-c", "ulimit -n 40; exec \"$0\" --exact \"$1\""])
        .arg(std::env::current_exe().unwrap())
        .arg("a_terminal_that_will_not_open_is_an_error")
        .env("PTYRA_TEST_FULL", "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
}
