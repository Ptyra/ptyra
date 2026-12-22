//! M30: Kitty graphics. Images live in a capped side table beside the grid, never in cells.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use std::{fs, sync::mpsc};

use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use ptyra::{base64, frame, kitty, Index, Screen};

/// A 2x3 RGBA PNG.
const PNG: [u8; 74] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 3, 8, 6, 0,
    0, 0, 185, 234, 222, 129, 0, 0, 0, 17, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31,
    132, 25, 48, 24, 0, 161, 121, 11, 245, 77, 196, 154, 7, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66,
    96, 130,
];

fn apc(control: &str, payload: &[u8]) -> Vec<u8> {
    format!("\x1b_G{control};{}\x1b\\", base64(payload)).into_bytes()
}

fn rows(screen: &Screen, count: u16) -> Vec<String> {
    (0..count).map(|row| screen.row(row)).collect()
}

#[test]
fn an_image_goes_to_the_side_table_and_not_to_cells() {
    let mut plain = Screen::new(6, 20);
    plain.feed(b"before\r\nafter");
    let mut screen = Screen::new(6, 20);
    let bytes = [
        &b"before\r\n"[..],
        &apc("a=T,f=100,i=7,s=2,v=3", &PNG),
        b"after",
    ]
    .concat();
    screen.feed(&bytes);
    assert_eq!(rows(&screen, 6), rows(&plain, 6));

    let images = screen.images();
    assert_eq!(images.len(), 1);
    let image = &images[0];
    assert_eq!(image.bytes.as_slice(), PNG.as_slice());
    assert_eq!(
        (image.id, image.format, image.width, image.height),
        (7, 100, 2, 3)
    );
    assert_eq!((image.row, image.col), (1, 0));

    let derived = ptyra::derived_text(&bytes, 20, false).unwrap();
    assert!(
        derived.contains("before") && derived.contains("after"),
        "{derived}"
    );
    assert!(!derived.contains(&base64(&PNG)[..16]), "{derived}");
}

#[test]
fn chunks_join_across_feeds_and_split_escapes() {
    let encoded = base64(&PNG);
    let (head, tail) = encoded.split_at(40);
    let mut stream = format!("\x1b_Ga=T,f=100,m=1;{head}\x1b\\").into_bytes();
    stream.extend(format!("\x1b_Gm=0;{tail}\x1b\\").into_bytes());
    stream.extend(b"x");
    let mut screen = Screen::new(4, 10);
    // One byte at a time crosses every boundary, including inside ESC \.
    for byte in &stream {
        screen.feed(std::slice::from_ref(byte));
    }
    assert_eq!(screen.row(0), "x");
    let images = screen.images();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].bytes.as_slice(), PNG.as_slice());
}

#[test]
fn an_image_over_the_cap_is_dropped_and_the_grid_is_unchanged() {
    let big = vec![7u8; frame::IMAGE_CAP + 1];
    let mut screen = Screen::new(4, 10);
    screen.feed(b"a");
    screen.feed(&apc("a=T,f=24,s=1,v=1", &big));
    screen.feed(b"b");
    assert_eq!(screen.row(0), "ab");
    assert!(screen.images().is_empty());
}

#[test]
fn the_pane_table_keeps_its_byte_cap() {
    let one = vec![1u8; frame::IMAGE_CAP];
    let mut screen = Screen::new(4, 10);
    let count = kitty::PANE_CAP / frame::IMAGE_CAP + 2;
    for id in 1..=count {
        screen.feed(&apc(&format!("a=t,f=24,i={id}"), &one));
    }
    let images = screen.images();
    let total: usize = images.iter().map(|image| image.bytes.len()).sum();
    assert!(total <= kitty::PANE_CAP, "{total}");
    assert_eq!(images.last().unwrap().id as usize, count, "newest kept");
    assert!(images.iter().all(|image| image.id != 1), "oldest dropped");
}

#[test]
fn clear_scroll_and_delete_free_the_entry() {
    for clear in [&b"\x1b[2J"[..], b"\x1b[3J", b"\x1bc"] {
        let mut screen = Screen::new(4, 10);
        screen.feed(&apc("a=T,f=100", &PNG));
        assert_eq!(screen.images().len(), 1);
        screen.feed(clear);
        assert!(screen.images().is_empty(), "{clear:?}");
    }

    let mut screen = Screen::new(4, 10);
    screen.feed(b"\r\n\r\n");
    screen.feed(&apc("a=T,f=100", &PNG));
    assert_eq!(screen.images()[0].row, 2);
    screen.feed(b"\r\n\r\n");
    assert_eq!(screen.images()[0].row, 1, "the anchor follows the scroll");
    screen.feed(b"\r\n");
    assert_eq!(screen.images()[0].row, 0);
    screen.feed(b"\r\n");
    assert!(screen.images().is_empty(), "scrolled off the grid");

    let mut screen = Screen::new(4, 10);
    screen.feed(&apc("a=T,f=100,i=1", &PNG));
    screen.feed(&apc("a=T,f=100,i=2", &PNG));
    screen.feed(b"\x1b_Ga=d,d=i,i=1\x1b\\");
    let ids: Vec<u32> = screen.images().iter().map(|image| image.id).collect();
    assert_eq!(ids, vec![2]);
    screen.feed(b"\x1b_Ga=d\x1b\\");
    assert!(screen.images().is_empty());
}

#[test]
fn only_direct_transmission_is_read_and_sixel_changes_no_cells() {
    let mut screen = Screen::new(4, 20);
    screen.feed(&apc("a=T,t=f", b"/etc/passwd"));
    screen.feed(&apc("a=T,t=s", b"/shm-name"));
    assert!(screen.images().is_empty(), "a named path is never opened");

    let mut plain = Screen::new(4, 20);
    plain.feed(b"one two");
    let mut sixel = Screen::new(4, 20);
    sixel.feed(b"one \x1bPq#0;2;0;0;0#1;2;100;100;0#1~~@@vv@@~~$-\x1b\\two");
    assert_eq!(rows(&sixel, 4), rows(&plain, 4));
    assert!(sixel.images().is_empty());
}

#[test]
fn a_server_sends_images_only_to_clients_that_accept_them() {
    let dir = scratch("e2e");
    let state = dir.join("state");
    let socket = format!(
        "{}/ptyra-m30-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let picture = dir.join("picture.bin");
    let mut bytes = b"before\n".to_vec();
    bytes.extend(apc("a=T,f=100,i=9,s=2,v=3", &PNG));
    bytes.extend(b"after\n");
    fs::write(&picture, &bytes).unwrap();

    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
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
    let mut server = Reap(server);
    let stderr = server.0.stderr.take().unwrap();
    let mut first = String::new();
    BufReader::new(stderr).read_line(&mut first).unwrap();
    let grid_path = format!(
        "{}/ptyra-{}.grid.sock",
        temp::dir().display(),
        server.0.id()
    );
    wait_until(|| Path::new(&grid_path).exists(), "grid socket", 15);

    let mut with = grid_client(&grid_path, r#"["images"]"#);
    let mut without = grid_client(&grid_path, "[]");

    let shown = rpc(
        &socket,
        "view.attach",
        &attach::params(&socket, r#"{"caps":["images"]}"#),
    );
    let viewer = id_of(&shown);
    assert!(shown.contains("\"caps_accepted\":[\"images\"]"), "{shown}");
    let blind = id_of(&rpc(&socket, "view.attach", &attach::params(&socket, "{}")));

    let cat = format!("cat {}", picture.display());
    let run = retry_run(&socket, None, &cat);
    assert!(run.contains("\"exit_code\":0"), "{run}");
    let block = id_of(&run);

    // The grid client with `images` gets a type 3 frame. The other one does not.
    let got = read_until_image(&mut with, Duration::from_secs(10)).expect("image frame");
    let decoded: frame::ImageFrame = ciborium::from_reader(got.as_slice()).unwrap();
    assert_eq!(decoded.bytes, PNG);
    assert_eq!((decoded.id, decoded.width, decoded.height), (9, 2, 3));
    assert!(read_until_image(&mut without, Duration::from_secs(2)).is_none());

    let frame_with = rpc(
        &socket,
        "view.frame",
        &format!(r#"{{"client":"{viewer}"}}"#),
    );
    assert!(frame_with.contains("\"images\":[{"), "{frame_with}");
    assert!(
        !frame_with.contains(&base64(&PNG)[..16]),
        "no bytes in the frame"
    );
    let image = rpc(
        &socket,
        "view.image",
        &format!(r#"{{"client":"{viewer}","id":9}}"#),
    );
    assert!(image.contains(&base64(&PNG)), "{image}");
    let frame_blind = rpc(&socket, "view.frame", &format!(r#"{{"client":"{blind}"}}"#));
    assert!(!frame_blind.contains("\"images\":[{"), "{frame_blind}");
    let refused = rpc(
        &socket,
        "view.image",
        &format!(r#"{{"client":"{blind}","id":9}}"#),
    );
    assert!(refused.contains("Rejected"), "{refused}");

    // Image bytes are not block text and not in the search index.
    let text = rpc(
        &socket,
        "block.get",
        &format!(r#"{{"id":"{block}","output":{{"mode":"head","max_bytes":4096}}}}"#),
    );
    assert!(text.contains("before") && text.contains("after"), "{text}");
    assert!(!text.contains(&base64(&PNG)[..16]), "{text}");
    let index = Index::open(&state.join("index.sqlite"));
    wait_until(
        || !index.search("picture").is_empty(),
        "the block is indexed",
        15,
    );
    assert!(index.search(&base64(&PNG)[..12]).is_empty());

    // The window draws the image, and a Kitty host terminal gets it from the terminal view.
    #[cfg(target_os = "macos")]
    {
        install_window(&socket);
        let window = window_output(&socket, &state, "image 2x3");
        assert!(window.contains("image 2x3"), "{window}");
    }
    let kitty_host = attach_output(&socket, Some("ghostty"), "\x1b_G");
    assert!(kitty_host.contains("\x1b_G"), "{kitty_host:?}");
    let plain_host = attach_output(&socket, None, "after");
    assert!(plain_host.contains("after"), "{plain_host:?}");
    assert!(!plain_host.contains("\x1b_G"), "{plain_host:?}");

    // Clearing the screen frees the entry.
    retry_run(&socket, None, "clear");
    wait_until(
        || {
            !rpc(
                &socket,
                "view.frame",
                &format!(r#"{{"client":"{viewer}"}}"#),
            )
            .contains("\"images\":[{")
        },
        "clear frees the image",
        15,
    );

    // Closing a pane frees its entry.
    let created = rpc(&socket, "pane.create", "{}");
    let pane = id_of(&created);
    retry_run(&socket, Some(&pane), &cat);
    let listed = |viewer: &str| {
        rpc(
            &socket,
            "view.frame",
            &format!(r#"{{"client":"{viewer}"}}"#),
        )
    };
    wait_until(
        || listed(&viewer).contains(&format!("\"pane\":\"{pane}\"")),
        "the new pane's image is listed",
        15,
    );
    let closed = rpc(&socket, "pane.close", &format!(r#"{{"pane":"{pane}"}}"#));
    assert!(closed.contains("\"result\""), "{closed}");
    wait_until(
        || !listed(&viewer).contains("\"images\":[{"),
        "closing the pane frees the image",
        15,
    );
}

fn grid_client(path: &str, caps: &str) -> UnixStream {
    let mut client = UnixStream::connect(path).expect("grid connect");
    writeln!(client, r#"{{"proto":1,"caps":{caps}}}"#).unwrap();
    let mut byte = [0u8; 1];
    loop {
        client.read_exact(&mut byte).expect("welcome");
        if byte[0] == b'\n' {
            break;
        }
    }
    client
}

/// Reads frames until a type 3 one, acking grid frames so the stream keeps moving.
fn read_until_image(stream: &mut UnixStream, within: Duration) -> Option<Vec<u8>> {
    let start = Instant::now();
    stream
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    while start.elapsed() < within {
        let mut len = [0u8; 4];
        if stream.read_exact(&mut len).is_err() {
            continue;
        }
        let len = u32::from_le_bytes(len) as usize;
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut rest = vec![0u8; len];
        stream.read_exact(&mut rest).expect("frame body");
        stream
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let ty = u16::from_le_bytes([rest[0], rest[1]]);
        if ty == 3 {
            return Some(rest[2..].to_vec());
        }
    }
    None
}

fn retry_run(socket: &str, pane: Option<&str>, command: &str) -> String {
    let mut params = serde_json::json!({"command": command, "wait": true, "timeout": 20000});
    if let Some(pane) = pane {
        params["pane"] = pane.into();
    }
    let mut ran = String::new();
    wait_until(
        || {
            ran = rpc(socket, "block.run", &params.to_string());
            ran.contains("\"result\"")
        },
        &format!("block.run {command}"),
        30,
    );
    let target = pane.map(|pane| format!(r#"{{"pane":"{pane}"}}"#));
    rpc(socket, "input.release", target.as_deref().unwrap_or("{}"));
    ran
}

#[cfg(target_os = "macos")]
fn install_window(socket: &str) {
    let from = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions/window");
    let status = Command::new("cargo")
        .args(["build", "--locked", "--manifest-path"])
        .arg(from.join("Cargo.toml"))
        .status()
        .expect("build window");
    assert!(status.success());
    let package = temp::dir().join("window");
    fs::create_dir_all(&package).unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(from.join("extension.json")).unwrap()).unwrap();
    manifest.as_object_mut().unwrap().remove("build");
    fs::write(package.join("extension.json"), manifest.to_string()).unwrap();
    fs::copy(
        from.join("target/debug/ptyra-window"),
        package.join("ptyra-window"),
    )
    .unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .current_dir(temp::dir())
        .env("PTYRA_SOCKET", socket)
        .args(["extension", "install", "--from", "window"])
        .status()
        .unwrap();
    assert!(status.success());
}

#[cfg(target_os = "macos")]
fn window_output(socket: &str, state: &Path, needle: &str) -> String {
    let mut window = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("window")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", socket)
        .env("PTYRA_STATE", state)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("window");
    let stdout = window.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut shown = String::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) && !shown.contains(needle) {
        while let Ok(line) = rx.try_recv() {
            shown.push_str(&line);
            shown.push('\n');
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = Reap(window);
    shown
}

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
            // Let one more frame arrive, so a missing image is not a race.
            thread::sleep(Duration::from_millis(500));
            while let Ok(bytes) = rx.try_recv() {
                captured.extend(bytes);
            }
            break;
        }
        thread::sleep(Duration::from_millis(30));
    }
    let _ = child.kill();
    let _ = child.wait();
    String::from_utf8_lossy(&captured).into_owned()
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

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m30-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

struct Reap(Child);

impl Drop for Reap {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.0.id() as i32, libc::SIGTERM);
        }
        let _ = self.0.wait();
    }
}

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;
