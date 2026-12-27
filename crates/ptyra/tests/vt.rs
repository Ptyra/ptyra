//! M33: modern VT through a real pane. The emulator is libghostty-vt.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use ptyra::frame::{decode_all, Color, ServerFrame, WireCell};
use ptyra::Screen;

// Every program below spells its visible text in octal escapes, so the echoed
// command line never contains the text a check looks for.

/// A program that asks the terminal where the cursor is gets the answer, and
/// `pty_in` marks those bytes as the terminal's, not typed.
#[test]
fn a_query_from_the_program_gets_the_terminal_reply() {
    let server = Server::start("reply");
    // Raw mode, so the 6-byte reply reaches `dd` without a newline.
    let ask = r#"stty raw -echo; printf '\033[H\033[6n'; r=$(dd bs=1 count=6 2>/dev/null); stty sane; [ "$r" = "$(printf '\033[1;1R')" ]"#;
    let run = server.run(ask);
    assert!(run.contains("\"exit_code\":0"), "{run}");
    let records = fs::read_to_string(server.state.join("records.jsonl")).unwrap();
    assert!(
        records.contains(r#""t":"terminal""#) && records.contains(r#""len":6"#),
        "{records}"
    );
}

/// Mode 2026: no grid frame shows the first half of a synchronized update, and a
/// update left open is still painted after the 150 ms cap.
#[test]
fn synchronized_output_holds_grid_frames_up_to_the_cap() {
    let server = Server::start("sync");
    let grid = server.grid();
    // The program prints how long the update stayed open. On a loaded machine that can
    // pass the cap, and then the cap must paint the first half.
    server.run(r"zmodload zsh/datetime; t=$EPOCHREALTIME; printf '\033[?2026h\101\101\101'; sleep 0.05; printf '\102\102\102\033[?2026l\n'; printf '\147\141\160=%d\n' $(( (EPOCHREALTIME - t) * 1000 ))");
    assert!(
        grid.any_row(|row| row.contains("AAABBB")),
        "the finished update was painted"
    );
    // The gap row is printed after the update, so it can reach the grid a frame later.
    assert!(
        grid.any_row(|row| row.starts_with("gap=")),
        "the gap row was painted"
    );
    let open_ms = grid
        .frames()
        .iter()
        .flat_map(|(_, rows)| rows.iter())
        .find_map(|row| row.strip_prefix("gap=")?.trim().parse::<u128>().ok())
        .expect("the program printed how long the update was open");
    let half = grid.frames().into_iter().find(|(_, rows)| {
        rows.iter()
            .any(|row| row.contains("AAA") && !row.contains("AAABBB"))
    });
    assert!(
        half.is_none() || open_ms >= ptyra::SYNC_CAP.as_millis(),
        "a half-painted frame reached the client while the update was open {open_ms} ms: {half:?}"
    );

    // Left open for 2 s: painted anyway, long before the reset.
    let started = Instant::now();
    server.run(r"printf '\033[?2026h\103\103\103'; sleep 2; printf '\033[?2026l\n'");
    let painted = grid
        .frames()
        .into_iter()
        .find(|(_, rows)| rows.iter().any(|row| row.contains("CCC")))
        .map(|(at, _)| at)
        .expect("the open update was painted");
    assert!(
        painted.duration_since(started) < Duration::from_millis(1500),
        "painted after {:?}",
        painted.duration_since(started)
    );
}

/// Mode 2027 is on from the start: a cluster is one width-2 cell and its spacer.
#[test]
fn a_grapheme_cluster_is_one_wide_cell() {
    let server = Server::start("graphemes");
    let grid = server.grid();
    // A, thumbs up + skin tone, B.
    server.run(r"printf '\101\360\237\221\215\360\237\217\275\102\n'");
    let row = grid
        .cells_row(|cells| cells.first().is_some_and(|cell| cell.text == "A"))
        .expect("the row with the cluster");
    assert_eq!(
        (
            row[1].text.as_str(),
            row[1].width,
            row[2].width,
            row[3].text.as_str()
        ),
        ("\u{1F44D}\u{1F3FD}", 2, 0, "B")
    );
}

/// A program that resets 2027 gets per-code-point widths.
#[test]
fn a_program_can_turn_clusters_off() {
    let thumbs = "\u{1F44D}\u{1F3FD}";
    let mut screen = Screen::new(2, 10);
    screen.feed(b"\x1b[?2027l");
    screen.feed(format!("A{thumbs}B").as_bytes());
    assert_ne!(
        screen.cell(0, 1).text,
        thumbs,
        "a program that resets 2027 gets code point widths"
    );
}

/// Program color reaches the host view. A default cell is not forced to the gray theme.
#[test]
fn paint_keeps_program_color_and_leaves_the_default_alone() {
    let mut screen = Screen::new(2, 24);
    screen.feed(b"\x1b[38;2;200;10;10mRed\x1b[0m plain");
    let paint = screen.paint();
    assert!(
        paint.contains("\x1b[38;2;200;10;10mRed\x1b[0m plain"),
        "{paint:?}"
    );
    assert!(!paint.contains("216;216;216"), "{paint:?}");
    assert!(!paint.contains("28;28;28"), "{paint:?}");
    assert!(paint.contains("\x1b[7m"), "the cursor is drawn, {paint:?}");
}

/// OSC 8 in the painted view has no control bytes in the URL.
#[test]
fn paint_passes_a_link_without_its_control_bytes() {
    let mut screen = Screen::new(2, 20);
    screen.feed(b"\x1b]8;;https://x.test\x1b\\Link\x1b]8;;\x1b\\");
    let paint = screen.paint();
    assert!(paint.contains("\x1b]8;;https://x.test\x1b\\"), "{paint:?}");
    assert!(paint.contains("Link"), "{paint:?}");
    assert!(!paint.contains('\u{7}'), "{paint:?}");
}

/// OSC 8 and SGR 58 and 59 reach the cell. `view.frame` lists the link.
#[test]
fn links_and_underline_colors_reach_the_cell() {
    let server = Server::start("cells");
    let grid = server.grid();
    let viewer = id_of(&server.rpc("view.attach", "{}"));
    server.run(r"printf '\033]8;;https://x.test\033\\\114\033]8;;\033\\ \033[4;58;2;10;20;30m\125\033[59m\126\033[0m\n'");
    let row = grid
        .cells_row(|cells| cells.first().is_some_and(|cell| cell.text == "L"))
        .expect("the row with the link");
    assert_eq!(row[0].link.as_deref(), Some("https://x.test"));
    assert_eq!(row[1].link, None);
    assert_eq!(
        (row[2].text.as_str(), row[2].underline.color),
        ("U", Color::Rgb(10, 20, 30))
    );
    assert_eq!(
        (row[3].text.as_str(), row[3].underline.color),
        ("V", Color::Default)
    );
    let frame = server.rpc("view.frame", &format!(r#"{{"client":"{viewer}"}}"#));
    assert!(frame.contains(r#""url":"https://x.test""#), "{frame}");
}

/// The terminal view hands links to its host as OSC 8, so the host opens one
/// only on its own modifier click.
#[test]
fn the_terminal_view_passes_links_to_the_host() {
    let server = Server::start("passthrough");
    server.run(r"printf '\033]8;;https://x.test\033\\\114\151\156\153\033]8;;\033\\\n'");
    let shown = attach_output(&server.socket, None, "Link");
    assert_eq!(
        shown.matches("\x1b]8;;https://x.test").count(),
        1,
        "{shown:?}"
    );
}

/// The terminal view passes a program's color through, and does not paint the
/// server's default gray onto a cell the program left alone.
#[test]
fn the_terminal_view_passes_program_color() {
    let server = Server::start("color");
    server.run(r"printf '\033[38;2;200;10;10mRed\033[0m plain\n'");
    let shown = attach_output(&server.socket, None, "38;2;200;10;10");
    assert!(shown.contains("38;2;200;10;10"), "{shown:?}");
    assert!(shown.contains("Red"), "{shown:?}");
    assert!(shown.contains("plain"), "{shown:?}");
    assert!(!shown.contains("216;216;216"), "{shown:?}");
}

/// Growing the host window grows the shell. The view keeps three history rows and
/// one status row, so a 40-row window holds a 36-row shell.
#[test]
fn the_terminal_view_follows_the_host_window() {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("pty");
    let mut cmd = CommandBuilder::new(env!("CARGO_BIN_EXE_ptyra"));
    let socket = temp::dir().join("host.sock");
    cmd.env("PTYRA_GRID_DIR", temp::dir());
    cmd.env("PTYRA_SOCKET", &socket);
    cmd.env("PTYRA_STATE", temp::dir().join("host"));
    cmd.env("TERM", "xterm-256color");
    cmd.env_remove("KITTY_WINDOW_ID");
    cmd.env_remove("TERM_PROGRAM");
    let mut child = pair.slave.spawn_command(cmd).expect("ptyra");

    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut captured = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        while let Ok(bytes) = rx.try_recv() {
            captured.extend(bytes);
        }
        if String::from_utf8_lossy(&captured).contains("edit") {
            break;
        }
        thread::sleep(Duration::from_millis(30));
    }
    pair.master
        .resize(PtySize {
            rows: 40,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("resize");
    thread::sleep(Duration::from_millis(400));
    let mut writer = pair.master.take_writer().expect("writer");
    writer
        .write_all(b"printf 'SIZE %s %s\\n' \"$LINES\" \"$COLUMNS\"\r")
        .expect("keys");
    let _ = writer.flush();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        while let Ok(bytes) = rx.try_recv() {
            captured.extend(bytes);
        }
        if String::from_utf8_lossy(&captured).contains("SIZE 36 100") {
            break;
        }
        thread::sleep(Duration::from_millis(30));
    }
    let shown = String::from_utf8_lossy(&captured).into_owned();
    {
        if let Ok(server) = fs::read_to_string(socket.with_extension("sock.pid")) {
            let server = server.trim();
            if !server.is_empty() {
                let _ = Command::new("kill").args(["-TERM", server]).status();
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        shown.contains("SIZE 36 100"),
        "the shell did not grow with the window: {shown:?}"
    );
}

/// OSC 9;4 is pane state in the tree, not a notice.
#[test]
fn progress_is_pane_state() {
    let server = Server::start("progress");
    let viewer = id_of(&server.rpc("view.attach", "{}"));
    server.run(r"printf '\033]9;4;1;42\033\\'");
    let frame = server.rpc("view.frame", &format!(r#"{{"client":"{viewer}"}}"#));
    assert!(
        frame.contains(r#""progress":{"state":"set","value":42}"#),
        "{frame}"
    );
    assert!(frame.contains(r#""notices":[]"#), "{frame}");
    server.run(r"printf '\033]9;4;0\033\\'");
    let frame = server.rpc("view.frame", &format!(r#"{{"client":"{viewer}"}}"#));
    assert!(frame.contains(r#""progress":null"#), "{frame}");
}

/// OSC 11 is answered from the server palette. DSR 996 reports the size owner's
/// appearance, and mode 2031 reports a change unasked.
#[test]
fn colors_and_appearance_are_answered() {
    let server = Server::start("colors");
    let ask = r#"stty raw -echo; printf '\033]11;?\007'; r=$(dd bs=1 count=24 2>/dev/null); stty sane; case "$r" in "$(printf '\033]11;rgb:')"*) true;; *) false;; esac"#;
    let run = server.run(ask);
    assert!(run.contains("\"exit_code\":0"), "{run}");

    let attached = server.rpc("view.attach", r#"{"appearance":"dark"}"#);
    let owner = id_of(&attached);
    let dsr = r#"stty raw -echo; printf '\033[?996n'; r=$(dd bs=1 count=9 2>/dev/null); stty sane; [ "$r" = "$(printf '\033[?997;1n')" ]"#;
    let run = server.run(dsr);
    assert!(run.contains("\"exit_code\":0"), "{run}");

    // The program turns on 2031 and waits for a report while the owner switches to light.
    let socket = server.socket.clone();
    let waiting = thread::spawn(move || {
        run_on(
            &socket,
            r#"stty raw -echo; printf '\033[?2031h'; r=$(dd bs=1 count=9 2>/dev/null); stty sane; [ "$r" = "$(printf '\033[?997;2n')" ]"#,
        )
    });
    thread::sleep(Duration::from_millis(1500));
    let changed = server.rpc(
        "view.appearance",
        &view::params(
            &attached,
            &format!(r#"{{"client":"{owner}","appearance":"light"}}"#),
        ),
    );
    assert!(changed.contains("\"result\""), "{changed}");
    let run = waiting.join().unwrap();
    assert!(run.contains("\"exit_code\":0"), "{run}");
}

/// With no appearance report, DSR 996 gets no answer.
#[test]
fn unknown_appearance_gets_no_answer() {
    let mut screen = Screen::new(4, 20);
    screen.feed(b"\x1b[?996n");
    assert!(screen.take_replies().is_empty());
}

/// OSC 22 reaches only the focused client.
#[test]
fn pointer_shape_goes_to_the_focused_client_only() {
    let server = Server::start("pointer");
    let focused = server.rpc("view.attach", "{}");
    assert!(focused.contains(r#""focused":true"#), "{focused}");
    let focused = id_of(&focused);
    let other = id_of(&server.rpc("view.attach", "{}"));
    server.run(r"printf '\033]22;pointer\033\\'");
    let shown = server.rpc("view.frame", &format!(r#"{{"client":"{focused}"}}"#));
    assert!(shown.contains(r#""pointer":"pointer""#), "{shown}");
    let hidden = server.rpc("view.frame", &format!(r#"{{"client":"{other}"}}"#));
    assert!(hidden.contains(r#""pointer":null"#), "{hidden}");
}

/// A `kitty` client sees the program's keyboard flags. Others do not. The terminal
/// view pushes them to a host that speaks the protocol.
#[test]
fn kitty_keyboard_flags_reach_kitty_clients() {
    let server = Server::start("kitty");
    let kitty = id_of(&server.rpc("view.attach", r#"{"caps":["kitty"]}"#));
    let plain = id_of(&server.rpc("view.attach", "{}"));
    // The program pushes flags 1 and holds the screen, as an editor would.
    let socket = server.socket.clone();
    thread::spawn(move || run_on(&socket, r"printf '\033[>1u'; sleep 4"));
    let mut seen = String::new();
    wait_until(
        || {
            seen = server.rpc("view.frame", &format!(r#"{{"client":"{kitty}"}}"#));
            seen.contains(r#""kitty_flags":1"#)
        },
        "kitty flags in view.frame",
        10,
    );
    let plain = server.rpc("view.frame", &format!(r#"{{"client":"{plain}"}}"#));
    assert!(plain.contains(r#""kitty_flags":null"#), "{plain}");
    let host = attach_output(&server.socket, Some("ghostty"), "\x1b[>1u");
    assert!(host.contains("\x1b[>1u"), "{host:?}");
}

/// Push, set, pop, and the `CSI ? u` query, as the pane's emulator keeps them.
#[test]
fn kitty_keyboard_push_set_pop_and_query() {
    let mut screen = Screen::new(4, 20);
    screen.feed(b"\x1b[>1u");
    assert_eq!(screen.vt_state().kitty_flags, 1);
    screen.feed(b"\x1b[=3;1u\x1b[?u");
    assert_eq!(screen.vt_state().kitty_flags, 3);
    assert_eq!(screen.take_replies(), b"\x1b[?3u");
    screen.feed(b"\x1b[<u");
    assert_eq!(screen.vt_state().kitty_flags, 0);
}

struct Server {
    child: Child,
    socket: String,
    state: PathBuf,
}

impl Server {
    fn start(name: &str) -> Self {
        let dir = temp::dir().join(format!("ptyra-m33-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        let state = dir.join("state");
        let socket = format!(
            "{}/ptyra-m33-{name}-{}.sock",
            temp::dir().display(),
            std::process::id()
        );
        let _ = fs::remove_file(&socket);
        let mut child = Command::new(env!("CARGO_BIN_EXE_ptyra"))
            .arg("serve")
            .env("SHELL", "/bin/zsh")
            .env("PTYRA_SKIP_USER_RC", "1")
            .env("PTYRA_GRID_DIR", temp::dir())
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", &state)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("serve");
        let mut first = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        wait_until(|| Path::new(&socket).exists(), "control socket", 15);
        Self {
            child,
            socket,
            state,
        }
    }

    fn rpc(&self, method: &str, params: &str) -> String {
        let authenticated;
        let params = if method == "view.attach" {
            authenticated = attach::params(&self.socket, params);
            &authenticated
        } else {
            params
        };
        rpc(&self.socket, method, params)
    }

    fn run(&self, command: &str) -> String {
        run_on(&self.socket, command)
    }

    fn grid(&self) -> GridFrames {
        let path = format!(
            "{}/ptyra-{}.grid.sock",
            temp::dir().display(),
            self.child.id()
        );
        wait_until(|| Path::new(&path).exists(), "grid socket", 15);
        GridFrames::connect(&path)
    }
}

/// `block.run` once the shell is ready, then gives the lease back.
fn run_on(socket: &str, command: &str) -> String {
    let params = serde_json::json!({"command": command, "wait": true, "timeout": 20000});
    let mut ran = String::new();
    wait_until(
        || {
            ran = rpc(socket, "block.run", &params.to_string());
            ran.contains("\"result\"")
        },
        &format!("block.run {command}"),
        30,
    );
    rpc(socket, "input.release", "{}");
    ran
}

fn rpc(socket: &str, method: &str, params: &str) -> String {
    let stream = UnixStream::connect(socket).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("timeout");
    let mut writer = stream.try_clone().expect("clone");
    writeln!(
        writer,
        r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{params}}}"#
    )
    .expect("write");
    let mut line = String::new();
    let _ = BufReader::new(stream).read_line(&mut line);
    line
}

fn id_of(text: &str) -> String {
    let pattern = "\"id\":\"";
    let start = text.find(pattern).unwrap_or_else(|| panic!("{text}")) + pattern.len();
    let end = text[start..].find('"').expect("end") + start;
    text[start..end].to_string()
}

type Cells = Vec<Vec<WireCell>>;

/// A grid client that acks every frame and keeps the screen after each one.
struct GridFrames(Arc<Mutex<Vec<(Instant, Cells)>>>);

impl GridFrames {
    fn connect(path: &str) -> Self {
        let mut client = UnixStream::connect(path).expect("grid connect");
        writeln!(client, r#"{{"proto":1,"caps":[]}}"#).unwrap();
        let mut byte = [0u8; 1];
        loop {
            client.read_exact(&mut byte).expect("welcome");
            if byte[0] == b'\n' {
                break;
            }
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let keep = Arc::clone(&seen);
        thread::spawn(move || {
            let mut screen: Cells = Vec::new();
            loop {
                let mut len = [0u8; 4];
                if client.read_exact(&mut len).is_err() {
                    return;
                }
                let mut rest = vec![0u8; u32::from_le_bytes(len) as usize];
                if client.read_exact(&mut rest).is_err() {
                    return;
                }
                let mut raw = len.to_vec();
                raw.extend(rest);
                let Ok(frames) = decode_all(&raw) else {
                    continue;
                };
                for frame in frames {
                    let seq = match frame {
                        ServerFrame::Snapshot(snap) => {
                            screen = snap.rows;
                            snap.seq
                        }
                        ServerFrame::GridDiff(diff) => {
                            for span in diff.rows {
                                let y = usize::from(span.y);
                                if screen.len() <= y {
                                    screen.resize(y + 1, Vec::new());
                                }
                                screen[y] = span.cells;
                            }
                            diff.seq
                        }
                        _ => continue,
                    };
                    keep.lock().unwrap().push((Instant::now(), screen.clone()));
                    let _ = writeln!(client, r#"{{"ack":{seq}}}"#);
                }
            }
        });
        Self(seen)
    }

    /// Each screen as text rows, with the time it arrived.
    fn frames(&self) -> Vec<(Instant, Vec<String>)> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .map(|(at, rows)| (*at, rows.iter().map(|row| row_text(row)).collect()))
            .collect()
    }

    fn any_row(&self, wanted: impl Fn(&str) -> bool) -> bool {
        let mut found = false;
        wait_until_quiet(|| {
            found = self
                .frames()
                .iter()
                .any(|(_, rows)| rows.iter().any(|row| wanted(row)));
            found
        });
        found
    }

    fn cells_row(&self, wanted: impl Fn(&[WireCell]) -> bool) -> Option<Vec<WireCell>> {
        let mut found = None;
        wait_until_quiet(|| {
            found = self
                .0
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find_map(|(_, rows)| rows.iter().find(|row| wanted(row)).cloned());
            found.is_some()
        });
        found
    }
}

fn row_text(row: &[WireCell]) -> String {
    row.iter().map(|cell| cell.text.as_str()).collect()
}

/// Polls for up to 5 s, without panicking, so the caller's assert shows what was seen.
fn wait_until_quiet(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) && !ready() {
        thread::sleep(Duration::from_millis(50));
    }
}

/// What `ptyra attach` writes to a host terminal, until `needle` shows up.
fn attach_output(socket: &str, term_program: Option<&str>, needle: &str) -> String {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 24,
            cols: 100,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("pty");
    let mut cmd = CommandBuilder::new(env!("CARGO_BIN_EXE_ptyra"));
    cmd.arg("attach");
    cmd.env("PTYRA_GRID_DIR", temp::dir());
    cmd.env("PTYRA_SOCKET", socket);
    cmd.env("TERM", "xterm-256color");
    cmd.env_remove("KITTY_WINDOW_ID");
    cmd.env_remove("TERM_PROGRAM");
    if let Some(program) = term_program {
        cmd.env("TERM_PROGRAM", program);
    }
    let mut child = pair.slave.spawn_command(cmd).expect("attach");
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut captured = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        while let Ok(bytes) = rx.try_recv() {
            captured.extend(bytes);
        }
        if String::from_utf8_lossy(&captured).contains(needle) {
            break;
        }
        thread::sleep(Duration::from_millis(30));
    }
    let _ = child.kill();
    let _ = child.wait();
    String::from_utf8_lossy(&captured).into_owned()
}

impl Drop for Server {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        let _ = self.child.wait();
    }
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str, secs: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(secs) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("{message}");
}

#[path = "support/view.rs"]
mod view;

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;

/// The wheel goes to a program in the form it asked for, and nowhere else.
#[test]
fn the_wheel_follows_the_programs_modes() {
    let mut screen = Screen::new(24, 80);
    assert_eq!(screen.wheel(-2, 4, 9), b"", "the shell");
    screen.feed(b"\x1b[?1049h");
    assert!(screen.vt_state().wheel);
    assert_eq!(screen.wheel(-2, 4, 9), b"\x1b[A\x1b[A");
    assert_eq!(screen.wheel(1, 4, 9), b"\x1b[B");
    screen.feed(b"\x1b[?1h");
    assert_eq!(screen.wheel(1, 4, 9), b"\x1bOB");
    screen.feed(b"\x1b[?1007l");
    assert_eq!(screen.wheel(1, 4, 9), b"");
    screen.feed(b"\x1b[?1000h\x1b[?1006h");
    assert_eq!(screen.wheel(-2, 4, 9), b"\x1b[<64;10;5M\x1b[<64;10;5M");
    assert_eq!(
        screen.wheel(1, 99, 999),
        b"\x1b[<65;80;24M",
        "kept on screen"
    );
    screen.feed(b"\x1b[?1006l");
    assert_eq!(screen.wheel(1, 4, 9), b"\x1b[Ma*%");
    screen.feed(b"\x1b[?1000l\x1b[?1049l");
    assert!(!screen.vt_state().wheel);
}

/// A button goes to a program only for the events it asked for, in the form it asked for.
#[test]
fn the_mouse_follows_the_programs_modes() {
    use ptyra::{Mouse, MouseAction::*, MouseButton::*};
    let mut screen = Screen::new(24, 80);
    let send = |screen: &Screen, action, button, ctrl| {
        let event = Mouse {
            action,
            button,
            ctrl,
            alt: false,
        };
        String::from_utf8(screen.mouse(event, 4, 9)).unwrap()
    };
    // Full screen is enough for the wheel, not for a button.
    screen.feed(b"\x1b[?1049h");
    assert!(!screen.vt_state().mouse);
    assert_eq!(send(&screen, Press, Left, false), "");
    screen.feed(b"\x1b[?1000h\x1b[?1006h");
    assert!(screen.vt_state().mouse);
    assert_eq!(send(&screen, Press, Left, false), "\x1b[<0;10;5M");
    assert_eq!(send(&screen, Move, Left, false), "", "clicks only");
    assert_eq!(send(&screen, Release, Left, false), "\x1b[<0;10;5m");
    assert_eq!(send(&screen, Press, Middle, false), "\x1b[<1;10;5M");
    assert_eq!(send(&screen, Press, Right, true), "\x1b[<18;10;5M");
    screen.feed(b"\x1b[?1002h");
    assert_eq!(send(&screen, Move, Left, false), "\x1b[<32;10;5M");
    screen.feed(b"\x1b[?1006l");
    assert_eq!(send(&screen, Press, Left, false), "\x1b[M *%");
    assert_eq!(send(&screen, Release, Left, false), "\x1b[M#*%");
    screen.feed(b"\x1b[?1000l\x1b[?1002l");
    assert!(!screen.vt_state().mouse);
}

/// DECSCUSR picks the cursor's shape. Until a program sends it, and after a reset, it is a block.
#[test]
fn a_program_picks_the_cursor_shape() {
    let mut screen = Screen::new(2, 10);
    assert_eq!(screen.cursor_shape(), "block");
    for (sent, shape) in [
        ("5", "bar"),
        ("6", "bar"),
        ("3", "underline"),
        ("4", "underline"),
        ("2", "block"),
        ("6", "bar"),
        ("0", "block"),
    ] {
        screen.feed(format!("\x1b[{sent} q").as_bytes());
        assert_eq!(screen.cursor_shape(), shape, "DECSCUSR {sent}");
    }
    screen.feed(b"\x1b[6 qhi");
    assert_eq!(screen.cursor_shape(), "bar");
    assert_eq!(
        screen.row(0),
        "hi",
        "reading the shape hides no changed row"
    );
}
