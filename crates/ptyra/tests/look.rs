//! M63: a saved look recolors panes, answers OSC color queries, and survives a restart.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ptyra::frame::{decode_all, Color, ServerFrame};
use ptyra::look::{Colors, Look};
use ptyra::Screen;
use serde_json::{json, Value};

fn theme() -> Colors {
    Colors {
        name: "Test".into(),
        foreground: "#aabbcc".into(),
        background: "#112233".into(),
        cursor: "#445566".into(),
        ansi: [
            "#000000".into(),
            "#010203".into(),
            "#00ff00".into(),
            "#0000ff".into(),
            "#111111".into(),
            "#222222".into(),
            "#333333".into(),
            "#444444".into(),
            "#555555".into(),
            "#666666".into(),
            "#777777".into(),
            "#888888".into(),
            "#999999".into(),
            "#aaaaaa".into(),
            "#bbbbbb".into(),
            "#cccccc".into(),
        ],
    }
}

fn look_with(colors: Option<Colors>) -> Look {
    Look {
        colors,
        prompt: ptyra::look::Prompt {
            style: "shell".into(),
            items: vec!["path".into(), "branch".into(), "duration".into()],
        },
    }
}

fn rgb_of(text: &str) -> Option<(u8, u8, u8)> {
    let start = text.find("rgb:")? + 4;
    let body = &text[start..];
    let mut parts = body.split('/');
    let parse = |part: &str| u8::from_str_radix(&part[..2.min(part.len())], 16).ok();
    Some((
        parse(parts.next()?)?,
        parse(parts.next()?)?,
        parse(parts.next()?)?,
    ))
}

/// A saved theme recolors text already on screen. Going back to no theme restores
/// the old red.
#[test]
fn a_saved_theme_recolors_text_already_on_screen() {
    let mut screen = Screen::new(4, 20);
    screen.feed(b"\x1b[31mX");
    let before = screen.cell(0, 0).fg;
    screen.set_colors(Some(&theme()));
    assert_eq!(
        screen.cell(0, 0).fg,
        Color::Rgb(0x01, 0x02, 0x03),
        "theme red, was {before:?}"
    );
    screen.set_colors(None);
    assert_eq!(screen.cell(0, 0).fg, before);
}

/// OSC 4, 10, 11, and 12 answer with the theme.
#[test]
fn osc_queries_answer_with_the_theme() {
    let mut screen = Screen::new(4, 20);
    screen.set_colors(Some(&theme()));
    screen.feed(b"\x1b]4;1;?\x07\x1b]10;?\x07\x1b]11;?\x07\x1b]12;?\x07");
    let reply = String::from_utf8_lossy(&screen.take_replies()).into_owned();
    assert_eq!(
        rgb_of(reply.split("]4;1;").nth(1).unwrap_or("")),
        Some((1, 2, 3)),
        "{reply}"
    );
    assert_eq!(
        rgb_of(reply.split("]10;").nth(1).unwrap_or("")),
        Some((0xaa, 0xbb, 0xcc)),
        "{reply}"
    );
    assert_eq!(
        rgb_of(reply.split("]11;").nth(1).unwrap_or("")),
        Some((0x11, 0x22, 0x33)),
        "{reply}"
    );
    assert_eq!(
        rgb_of(reply.split("]12;").nth(1).unwrap_or("")),
        Some((0x44, 0x55, 0x66)),
        "{reply}"
    );
}

/// A program's own OSC 4 color wins over a theme saved later.
#[test]
fn a_programs_own_color_wins() {
    let mut screen = Screen::new(4, 20);
    screen.feed(b"\x1b]4;1;rgb:aa/bb/cc\x1b\\\x1b[31mX");
    screen.set_colors(Some(&theme()));
    assert_eq!(screen.cell(0, 0).fg, Color::Rgb(0xaa, 0xbb, 0xcc));
    screen.feed(b"\x1b]4;1;?\x07");
    let reply = String::from_utf8_lossy(&screen.take_replies()).into_owned();
    assert_eq!(rgb_of(&reply), Some((0xaa, 0xbb, 0xcc)), "{reply}");
}

/// `look.set` without a view token is rejected and writes nothing.
#[test]
fn look_set_needs_a_view_token() {
    let server = Server::start("token");
    let before = json(&server.rpc("look.get", "{}"));
    let refused = server.rpc(
        "look.set",
        &json!({"look": look_with(Some(theme()))}).to_string(),
    );
    assert!(refused.contains("Rejected"), "{refused}");
    let after = json(&server.rpc("look.get", "{}"));
    assert_eq!(before["result"], after["result"], "{after}");
    assert!(
        !server.state.join("look.json").exists(),
        "look.set without a token wrote look.json"
    );
}

/// A bad look is rejected whole and changes nothing.
#[test]
fn a_bad_look_changes_nothing() {
    let server = Server::start("bad");
    let attached = server.rpc("view.attach", "{}");
    let saved = look_with(Some(theme()));
    let ok = server.rpc(
        "look.set",
        &view::params(&attached, &json!({"look": saved}).to_string()),
    );
    assert!(ok.contains("\"result\""), "{ok}");
    let before = json(&server.rpc("look.get", "{}"))["result"].clone();

    let bad = [
        json!({"colors": {"name": "x", "foreground": "red", "background": "#112233", "cursor": "#445566", "ansi": theme().ansi}, "prompt": {"style": "shell", "items": ["path"]}}),
        json!({"colors": {"name": "x", "foreground": "#aabbcc", "background": "#112233", "cursor": "#445566", "ansi": &theme().ansi[..15]}, "prompt": {"style": "shell", "items": ["path"]}}),
        json!({"colors": null, "prompt": {"style": "fancy", "items": ["path"]}}),
        json!({"colors": null, "prompt": {"style": "simple", "items": ["path", "path"]}}),
    ];
    for look in bad {
        let reply = server.rpc(
            "look.set",
            &view::params(&attached, &json!({"look": look}).to_string()),
        );
        assert!(reply.contains("Invalid look"), "{reply}");
        assert_eq!(
            json(&server.rpc("look.get", "{}"))["result"],
            before,
            "{reply}"
        );
    }
}

/// The look survives a server restart.
#[test]
fn the_look_survives_a_restart() {
    let state = scratch("restart").join("state");
    let saved = look_with(Some(theme()));
    {
        let server = Server::start_in("restart", &state);
        let attached = server.rpc("view.attach", "{}");
        let reply = server.rpc(
            "look.set",
            &view::params(&attached, &json!({"look": saved}).to_string()),
        );
        assert!(reply.contains("\"result\""), "{reply}");
        let mode = fs::metadata(state.join("look.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
    let server = Server::start_in("restart-again", &state);
    let got = json(&server.rpc("look.get", "{}"));
    assert_eq!(got["result"]["colors"]["name"], "Test", "{got}");
    assert_eq!(got["result"]["colors"]["ansi"][1], "#010203", "{got}");
}

/// A pane nobody is typing in is repainted by the save itself.
#[test]
fn an_idle_pane_is_recolored_at_once() {
    let server = Server::start("idle");
    let attached = server.rpc("view.attach", "{}");
    let mut grid = server.grid();
    while let Some(palette) = next_snapshot(&mut grid) {
        assert!(palette.is_empty());
    }
    let saved = server.rpc(
        "look.set",
        &view::params(
            &attached,
            &json!({"look": look_with(Some(theme()))}).to_string(),
        ),
    );
    assert!(saved.contains("\"result\""), "{saved}");
    let palette = next_snapshot(&mut grid).expect("no repaint after look.set");
    assert_eq!(palette.len(), 259);
    assert_eq!(palette[257], (0x11, 0x22, 0x33, 255));
}

/// A damaged look file is the default look, and the server still starts.
#[test]
fn a_damaged_look_file_is_the_default() {
    let state = scratch("damaged").join("state");
    fs::create_dir_all(&state).unwrap();
    fs::write(state.join("look.json"), "{").unwrap();
    let server = Server::start_in("damaged", &state);
    let got = json(&server.rpc("look.get", "{}"));
    assert_eq!(got["result"], json!(Look::default()), "{got}");
}

/// With no saved look, a grid snapshot sends no palette.
#[test]
fn no_look_sends_no_palette() {
    let server = Server::start("nopalette");
    let palette = server.snapshot_palette();
    assert!(palette.is_empty(), "{palette:?}");
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| panic!("{text}"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m63-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

struct Server {
    child: Child,
    socket: String,
    state: PathBuf,
}

impl Server {
    fn start(name: &str) -> Self {
        Self::start_in(name, &scratch(name).join("state"))
    }

    fn start_in(name: &str, state: &Path) -> Self {
        fs::create_dir_all(state).expect("state");
        let socket = format!(
            "{}/ptyra-m63-{name}-{}.sock",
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
            .env("PTYRA_STATE", state)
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
            state: state.to_path_buf(),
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
        let stream = UnixStream::connect(&self.socket).expect("connect");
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

    fn grid(&self) -> UnixStream {
        let path = format!(
            "{}/ptyra-{}.grid.sock",
            temp::dir().display(),
            self.child.id()
        );
        wait_until(|| Path::new(&path).exists(), "grid socket", 15);
        let mut client = UnixStream::connect(&path).expect("grid connect");
        writeln!(client, r#"{{"proto":1,"caps":[]}}"#).unwrap();
        let mut byte = [0u8; 1];
        loop {
            client.read_exact(&mut byte).expect("welcome");
            if byte[0] == b'\n' {
                break;
            }
        }
        client
    }

    fn snapshot_palette(&self) -> Vec<(u8, u8, u8, u8)> {
        next_snapshot(&mut self.grid()).expect("no snapshot")
    }
}

/// Acks every frame until a snapshot arrives, for up to 5 seconds. Returns its palette.
fn next_snapshot(client: &mut UnixStream) -> Option<Vec<(u8, u8, u8, u8)>> {
    client
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        let mut len = [0u8; 4];
        if client.read_exact(&mut len).is_err() {
            continue;
        }
        let mut raw = len.to_vec();
        raw.resize(4 + u32::from_le_bytes(len) as usize, 0);
        client.read_exact(&mut raw[4..]).expect("frame");
        for frame in decode_all(&raw).unwrap_or_default() {
            let (seq, palette) = match frame {
                ServerFrame::Snapshot(snap) => (snap.seq, Some(snap.palette)),
                ServerFrame::GridDiff(diff) => (diff.seq, None),
                _ => continue,
            };
            let _ = writeln!(client, r#"{{"ack":{seq}}}"#);
            if palette.is_some() {
                return palette;
            }
        }
    }
    None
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
