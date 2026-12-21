//! M35: native window quality (PRD section 7, "Native window (M35)").
//!
//! Server checks and shaping checks run anywhere on macOS. The window checks open a
//! real `ptyra window`. The ones that press the hotkey, palette rows, and ask
//! buttons, or read the accessibility tree, need Accessibility permission for the
//! process running the tests. Without it they print why and skip.

#![cfg(target_os = "macos")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ptyra_window::{FontSpec, Shaper};
use serde_json::{json, Value};

// ---------------------------------------------------------------- server

/// `view.frame` has the cursor and the default colors, and the colors follow the
/// focused view's appearance. A program sees the change through OSC 11.
#[test]
fn the_frame_has_the_cursor_and_colors_that_follow_appearance() {
    let server = Server::start("colors", &[]);
    let attached = server.rpc("view.attach", r#"{"appearance":"dark"}"#);
    let client = json(&attached)["result"]["id"].as_str().unwrap().to_owned();
    server.rpc("view.focus", &view::params(&attached, "{}"));
    server.run("true");
    let frame = server.frame(&client);
    assert_eq!(
        frame["colors"],
        json!({"fg": "#d8d8d8", "bg": "#1c1c1c"}),
        "{frame}"
    );
    let cursor = &frame["cursor"];
    assert!(cursor["row"].is_u64() && cursor["col"].is_u64(), "{frame}");
    assert_eq!(cursor["visible"], json!(true), "{frame}");

    server.rpc(
        "view.appearance",
        &view::params(
            &attached,
            &json!({"client": client, "appearance": "light"}).to_string(),
        ),
    );
    let frame = server.frame(&client);
    assert_eq!(
        frame["colors"],
        json!({"fg": "#1c1c1c", "bg": "#f7f7f7"}),
        "{frame}"
    );
    let ask = r#"stty raw -echo; printf '\033]11;?\007'; r=$(dd bs=1 count=24 2>/dev/null); stty sane; case "$r" in *rgb:f7f7/f7f7/f7f7*) true;; *) false;; esac"#;
    assert_eq!(
        server.run(ask)["block"]["exit_code"],
        json!(0),
        "OSC 11 light"
    );
}

/// `view.inspect` returns the cell at a row and column and the pane's recent control
/// sequences, escaped.
#[test]
fn inspect_returns_the_cell_and_recent_sequences() {
    let server = Server::start("inspect", &[]);
    let client = server.attach("{}");
    server.run(r"printf '\033[1mM35BOLD\033[0m\n'");
    let (row, col) = server.find_text(&client, "M35BOLD");
    let inspected = json(&server.rpc(
        "view.inspect",
        &json!({"client": client, "row": row, "col": col}).to_string(),
    ))["result"]
        .clone();
    assert_eq!(inspected["cell"]["text"], json!("M"), "{inspected}");
    assert_eq!(inspected["cell"]["bold"], json!(true), "{inspected}");
    let sequences: Vec<&str> = inspected["sequences"]
        .as_array()
        .expect("sequences")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(sequences.len() <= 32, "{sequences:?}");
    assert!(sequences.contains(&r"\e[1m"), "{sequences:?}");
    assert!(
        sequences.iter().any(|seq| seq.starts_with(r"\e]133;")),
        "{sequences:?}"
    );
}

/// `tab.rename` stores the title, and `pane.list` and the layout tree show it.
#[test]
fn tab_rename_shows_in_the_list_and_the_tree() {
    let server = Server::start("rename", &[]);
    let client = server.attach("{}");
    server.run("true");
    let listed = json(&server.rpc("pane.list", "{}"));
    let tab = listed["result"][0]["tab"]
        .as_str()
        .expect("tab id")
        .to_string();
    let renamed = server.rpc(
        "tab.rename",
        &json!({"tab": tab, "title": "m35-renamed"}).to_string(),
    );
    assert!(renamed.contains("\"result\""), "{renamed}");
    assert!(server.rpc("pane.list", "{}").contains("m35-renamed"));
    assert!(server.frame(&client)["layout"]
        .to_string()
        .contains("m35-renamed"));
    let rejected = server.rpc("tab.rename", r#"{"tab":"nope","title":"x"}"#);
    assert!(rejected.contains("\"error\""), "{rejected}");
}

// ---------------------------------------------------------------- shaping

const LIGATURE_FONT: &str = "JetBrains Mono";

fn has_font(family: &str) -> bool {
    let shaper = Shaper::new(&FontSpec::parse(Some(family), 13.0, "", ""));
    shaper.family() == family
}

/// Ligatures come from the font's features, and `-calt` turns them off. Each glyph
/// stays on its cell column.
#[test]
fn shaping_applies_ligatures_and_features() {
    if !has_font(LIGATURE_FONT) {
        eprintln!("skip: {LIGATURE_FONT} is not installed");
        return;
    }
    let on = Shaper::new(&FontSpec::parse(Some(LIGATURE_FONT), 13.0, "", ""));
    let off = Shaper::new(&FontSpec::parse(Some(LIGATURE_FONT), 13.0, "-calt", ""));
    let cells = ["=", "=", ">", " ", "a"];
    let shaped_on = on.shape(&cells, false, false);
    let shaped_off = off.shape(&cells, false, false);
    let ids = |glyphs: &[ptyra_window::Glyph]| -> Vec<u16> {
        glyphs.iter().map(|glyph| glyph.id).collect()
    };
    assert_ne!(ids(&shaped_on), ids(&shaped_off), "calt made no ligature");
    let cols: Vec<u16> = shaped_off.iter().map(|glyph| glyph.col).collect();
    assert_eq!(
        cols,
        vec![0, 1, 2, 4],
        "spaces draw nothing: {shaped_off:?}"
    );
    assert!(shaped_on.iter().all(|glyph| glyph.col < 5), "{shaped_on:?}");
}

/// CJK and emoji come from the fallback cascade. Emoji are color glyphs, and a wide
/// glyph sits on its first cell.
#[test]
fn shaping_falls_back_for_cjk_and_emoji() {
    let shaper = Shaper::new(&FontSpec::parse(None, 13.0, "", ""));
    let shaped = shaper.shape(&["a", "漢", "", "😀", ""], false, false);
    assert_eq!(shaped.len(), 3, "{shaped:?}");
    let primary = shaped[0].font.clone();
    assert_eq!(shaped[1].col, 1);
    assert_ne!(shaped[1].font, primary, "CJK fell back: {shaped:?}");
    assert_eq!(shaped[2].col, 3);
    assert!(shaped[2].font.contains("Emoji"), "{shaped:?}");
    assert!(shaped[2].color && !shaped[0].color, "{shaped:?}");
}

/// Variable axes reach the font.
#[test]
fn shaping_applies_variable_axes() {
    let plain = Shaper::new(&FontSpec::parse(None, 13.0, "", ""));
    if plain.variation("wght").is_none() {
        eprintln!("skip: the system monospaced font has no wght axis");
        return;
    }
    let heavy = Shaper::new(&FontSpec::parse(None, 13.0, "", "wght=700"));
    let weight = heavy.variation("wght").expect("wght");
    assert!((weight - 700.0).abs() < 1.0, "wght {weight}");
    let (width, height) = heavy.cell();
    assert!(width > 4.0 && height > width, "cell {width}x{height}");
}

// ---------------------------------------------------------------- window

/// The benchmark mode runs and prints its numbers. The budget itself is checked
/// on a release build by `scripts/window-bench.sh`.
#[test]
fn the_bench_mode_prints_p50_and_p99() {
    // The bench opens a window, which would take the front from a test that types.
    let _focus = FOCUS.lock().unwrap_or_else(|e| e.into_inner());
    let server = Server::start("bench", &[]);
    let out = Command::new(ext::ptyra_bin())
        .args(["window", "--bench", "30"])
        .env("PTYRA_STATE", &server.state)
        .env("PTYRA_SOCKET", &server.socket)
        .output()
        .expect("bench");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let line = text
        .lines()
        .find(|line| line.starts_with("frames 30 "))
        .unwrap_or("");
    assert!(line.contains(" p50 ") && line.contains(" p99 "), "{text}");
}

/// The window reports the system appearance, and the server's colors follow it.
#[test]
fn the_window_follows_the_system_appearance() {
    let server = Server::start("appearance", &[]);
    let dark = Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("Dark"));
    // Start with the opposite appearance so the default cannot pass the test.
    let other = if dark { "light" } else { "dark" };
    let attached = server.rpc("view.attach", &json!({"appearance": other}).to_string());
    server.rpc("view.focus", &view::params(&attached, "{}"));
    let bg = if dark { "#1c1c1c" } else { "#f7f7f7" };
    assert_ne!(server.frame("")["colors"]["bg"], json!(bg));
    let mut window = server.window(&[]);
    wait_until(
        || {
            assert_eq!(window.child.try_wait().unwrap(), None, "window exited");
            let frame = server.frame("");
            frame["colors"]["bg"] == json!(bg)
        },
        &format!("colors follow the system ({bg})"),
        20,
    );
}

/// While the window is key and the keyboard pane has echo off, secure event input
/// is on for the window's process. It goes off when echo comes back.
#[test]
fn secure_input_follows_the_secret_pane() {
    let server = Server::start("secure", &[]);
    server.run("true");
    let mut window = server.window(&[]);
    let pid = window.child.id();
    let stdout = window.child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line.contains("[echo off:")).is_err() {
                break;
            }
        }
    });
    let next = || {
        rx.recv_timeout(Duration::from_secs(30))
            .expect("window frame")
    };
    assert!(!next());
    if ax::trusted() {
        ax::raise(pid as i32);
    }
    assert_ne!(secure_input_pid(), Some(pid), "on before any secret");
    // The next prompt may not be up yet when `run` returns, and block.run is Busy until it is.
    let start = Instant::now();
    loop {
        let reply = server.rpc(
            "block.run",
            r#"{"command":"stty -echo; read -r answer; stty echo","wait":false}"#,
        );
        if reply.contains(r#""result""#) {
            break;
        }
        // The window comes to the front, so a key someone types on this machine lands in
        // its prompt editor, and block.run is Busy while that line holds text. Delete it
        // the way a person would.
        let pending = json(&server.rpc("pane.pending_input", "{}"))["result"]["pending"]
            .as_str()
            .unwrap_or("")
            .chars()
            .count();
        keys::delete_to(pid as i32, pending);
        if start.elapsed() > Duration::from_secs(10) {
            // A key typed into the raised window leaves the line dirty.
            let screen = server.frame(&server.attach("{}"))["text"].clone();
            let pending = server.rpc("pane.pending_input", "{}");
            panic!("block.run at the next prompt: {reply}\nscreen: {screen}\npending: {pending}");
        }
        thread::sleep(Duration::from_millis(100));
    }
    while !next() {}
    // Secure input is on only while the window is key. Without Accessibility the test
    // cannot raise it, and macOS may keep another app in front on a shared desktop.
    // Only a window that stayed in front for the last 2 s without secure input fails:
    // someone switching apps meanwhile is the shared desktop, not the window.
    let mut front_since: Option<Instant> = None;
    let start = Instant::now();
    loop {
        if ax::trusted() {
            ax::raise(pid as i32);
        }
        let front = front_pid() == Some(pid);
        front_since = if front {
            front_since.or(Some(Instant::now()))
        } else {
            None
        };
        if front && secure_input_pid() == Some(pid) {
            break;
        }
        if start.elapsed() > Duration::from_secs(10) {
            if front_since.is_none_or(|since| since.elapsed() < Duration::from_secs(2)) {
                eprintln!("skip: another app took the front while the secret was open");
                return;
            }
            panic!(
                "secure input off with the window in front for {:?}",
                front_since.map(|since| since.elapsed())
            );
        }
        thread::sleep(Duration::from_millis(100));
    }
    let sent = server.rpc("pane.send_keys", r#"{"keys":"\n"}"#);
    assert!(sent.contains("result"), "{sent}");
    server.rpc("input.release", "{}");
    while next() {}
    wait_until(|| secure_input_pid() != Some(pid), "secure input off", 15);
}

/// Everything a person reaches with accessibility: the screen text, history, an ask
/// answered with its button, the palette, the inspector, typed keys, and the quick
/// terminal hotkey.
#[test]
fn the_window_is_readable_and_drivable_with_accessibility() {
    if !ax::trusted() {
        eprintln!("skip: the test process has no Accessibility permission");
        return;
    }
    let server = Server::start("ax", &[]);
    let watcher = server.attach("{}");
    server.run("echo m35-visible");
    server.rpc(
        "ask.open",
        r#"{"prompt":"m35 ship?","choices":[{"label":"m35yes","keys":"y"}]}"#,
    );
    let window = server.window(&[]);
    let pid = i32::try_from(window.child.id()).expect("pid");

    // VoiceOver reads the screen, the history, and the open ask.
    let find = |role: &str, text: &str| {
        let mut found = None;
        wait_until(
            || {
                found = ax::tree(pid)
                    .into_iter()
                    .find(|node| node.role == role && node.text().contains(text));
                found.is_some()
            },
            &format!("{role} with {text:?} in {:#?}", ax::tree(pid)),
            20,
        );
        found.unwrap()
    };
    find("AXTextArea", "m35-visible");
    find("AXStaticText", "echo m35-visible");
    find("AXStaticText", "m35 ship?");
    let yes = find("AXButton", "m35yes");
    ax::press(&yes);
    wait_until(
        || {
            server.frame(&watcher)["asks"]
                .as_array()
                .is_some_and(Vec::is_empty)
        },
        "the ask button answered",
        10,
    );

    // The palette lists the actions, and its New Tab row makes a tab.
    let tabs = || {
        server.frame(&watcher)["layout"]["tabs"]
            .as_array()
            .map_or(0, Vec::len)
    };
    let before = tabs();
    ax::press(&find("AXButton", "Commands"));
    for action in [
        "New Tab",
        "Rename Tab",
        "Resize to Window",
        "Copy",
        "Search",
    ] {
        find("AXButton", action);
    }
    ax::press(&find("AXButton", "New Tab"));
    wait_until(|| tabs() == before + 1, "New Tab from the palette", 10);

    // The inspector shows recent control sequences.
    ax::press(&find("AXButton", "Inspector"));
    find("AXStaticText", r"\e]133;");

    // Typed keys reach the pane through view.input. They are posted to the window's
    // process, so another app in front can neither drop them nor receive them.
    ax::raise(pid);
    keys::type_text_to(pid, "echo m35-typed\r");
    wait_until(
        || server.rpc("block.list", "{}").contains("echo m35-typed"),
        "typed command",
        10,
    );

    // The hotkey shows and hides the quick terminal.
    let quick = || {
        ax::tree(pid)
            .iter()
            .any(|node| node.role == "AXWindow" && node.text().contains("Quick Terminal"))
    };
    assert!(!quick(), "quick terminal shown before the hotkey");
    keys::control_backtick();
    wait_until(quick, "the hotkey shows the quick terminal", 5);
    keys::control_backtick();
    wait_until(|| !quick(), "the hotkey hides the quick terminal", 5);
}

/// No bus method shows the quick terminal.
#[test]
fn no_api_call_shows_the_quick_terminal() {
    let server = Server::start("noquick", &[]);
    for method in ["window.quick", "view.quick", "quick.show"] {
        let reply = server.rpc(method, "{}");
        assert!(reply.contains("\"error\""), "{method}: {reply}");
    }
}

// ---------------------------------------------------------------- helpers

fn secure_input_pid() -> Option<u32> {
    let out = Command::new("ioreg")
        .args(["-l", "-w", "0"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let at = text.find("kCGSSessionSecureInputPID\"=")?;
    let digits: String = text[at + 27..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// The pid of the frontmost app, as the window server reports it.
fn front_pid() -> Option<u32> {
    let front = Command::new("lsappinfo").arg("front").output().ok()?;
    let asn = String::from_utf8_lossy(&front.stdout).trim().to_string();
    let info = Command::new("lsappinfo")
        .args(["info", "-only", "pid", &asn])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&info.stdout);
    text.rsplit('=').next()?.trim().parse().ok()
}

static FOCUS: std::sync::Mutex<()> = std::sync::Mutex::new(());
struct Window {
    child: Child,
    _focus: std::sync::MutexGuard<'static, ()>,
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Server {
    child: Child,
    socket: String,
    state: PathBuf,
}

impl Server {
    fn start(name: &str, env: &[(&str, &str)]) -> Self {
        let state = scratch(name).join("state");
        let socket = format!(
            "{}/ptyra-m35-{name}-{}.sock",
            temp::dir().display(),
            std::process::id()
        );
        let _ = fs::remove_file(&socket);
        let mut command = Command::new(ext::ptyra_bin());
        command
            .arg("serve")
            .env("SHELL", "/bin/zsh")
            .env("PTYRA_SKIP_USER_RC", "1")
            .env("PTYRA_GRID_DIR", temp::dir())
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", &state)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        for (key, value) in env {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("serve");
        let mut first = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        wait_until(|| Path::new(&socket).exists(), "control socket", 15);
        let server = Self {
            child,
            socket,
            state,
        };
        ext::install(&server.socket, "window", env!("CARGO_BIN_EXE_ptyra-window"));
        server
    }

    fn window(&self, args: &[&str]) -> Window {
        let focus = FOCUS.lock().unwrap_or_else(|e| e.into_inner());
        let child = Command::new(ext::ptyra_bin())
            .arg("window")
            .args(args)
            .env("PTYRA_GRID_DIR", temp::dir())
            .env("PTYRA_SOCKET", &self.socket)
            .env("PTYRA_STATE", &self.state)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("window");
        Window {
            child,
            _focus: focus,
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

    fn attach(&self, params: &str) -> String {
        json(&self.rpc("view.attach", params))["result"]["id"]
            .as_str()
            .expect("client id")
            .to_string()
    }

    fn frame(&self, client: &str) -> Value {
        json(&self.rpc("view.frame", &json!({ "client": client }).to_string()))["result"].clone()
    }

    fn run(&self, command: &str) -> Value {
        let params = json!({"command": command, "wait": true, "timeout": 20000});
        let mut ran = String::new();
        wait_until(
            || {
                ran = self.rpc("block.run", &params.to_string());
                ran.contains("\"result\"")
            },
            &format!("block.run {command}"),
            30,
        );
        self.rpc("input.release", "{}");
        json(&ran)["result"].clone()
    }

    /// The row and column where `needle` last shows in `view.frame` text.
    fn find_text(&self, client: &str, needle: &str) -> (usize, usize) {
        let mut found = None;
        wait_until(
            || {
                let text = self.frame(client)["text"]
                    .as_str()
                    .unwrap_or("")
                    .to_string();
                found = text
                    .split('\n')
                    .collect::<Vec<_>>()
                    .into_iter()
                    .enumerate()
                    .rev()
                    .find_map(|(row, line)| {
                        line.find(needle)
                            .map(|col| (row, line[..col].chars().count()))
                    });
                found.is_some()
            },
            &format!("{needle} on screen"),
            10,
        );
        found.unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        let _ = self.child.wait();
    }
}

fn json(text: &str) -> Value {
    serde_json::from_str(text.trim()).unwrap_or(Value::Null)
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m35-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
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

/// A thin reader of another process's accessibility tree, as VoiceOver sees it.
mod ax {
    use std::ptr::NonNull;

    use objc2_application_services::{AXIsProcessTrusted, AXUIElement};
    use objc2_core_foundation::{CFArray, CFRetained, CFString, CFType};

    #[derive(Debug)]
    pub struct Node {
        pub role: String,
        pub title: String,
        pub value: String,
        pub description: String,
        #[allow(dead_code)] // kept for `press`
        element: CFRetained<AXUIElement>,
    }

    impl Node {
        pub fn text(&self) -> String {
            format!("{} {} {}", self.title, self.value, self.description)
        }
    }

    pub fn trusted() -> bool {
        unsafe { AXIsProcessTrusted() }
    }

    fn attribute(element: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
        let mut value: *const CFType = std::ptr::null();
        let name = CFString::from_str(name);
        let error = unsafe { element.copy_attribute_value(&name, NonNull::from(&mut value)) };
        if error.0 != 0 || value.is_null() {
            return None;
        }
        Some(unsafe { CFRetained::from_raw(NonNull::new_unchecked(value.cast_mut())) })
    }

    fn string(element: &AXUIElement, name: &str) -> String {
        attribute(element, name)
            .and_then(|value| value.downcast::<CFString>().ok())
            .map(|value| value.to_string())
            .unwrap_or_default()
    }

    fn children(element: &AXUIElement) -> Vec<CFRetained<AXUIElement>> {
        let Some(list) =
            attribute(element, "AXChildren").and_then(|value| value.downcast::<CFArray>().ok())
        else {
            return Vec::new();
        };
        let list: CFRetained<CFArray<AXUIElement>> = unsafe { CFRetained::cast_unchecked(list) };
        list.iter().collect()
    }

    /// Every element under the application, depth first.
    pub fn tree(pid: i32) -> Vec<Node> {
        let app = unsafe { AXUIElement::new_application(pid) };
        let mut out = Vec::new();
        let mut stack = vec![app];
        while let Some(element) = stack.pop() {
            if out.len() > 5000 {
                break;
            }
            stack.extend(children(&element));
            out.push(Node {
                role: string(&element, "AXRole"),
                title: string(&element, "AXTitle"),
                value: string(&element, "AXValue"),
                description: string(&element, "AXDescription"),
                element,
            });
        }
        out
    }

    pub fn press(node: &Node) {
        let error = unsafe { node.element.perform_action(&CFString::from_str("AXPress")) };
        assert_eq!(error.0, 0, "AXPress {node:?}");
    }

    /// Brings the app's main window to the front, as a click on it would.
    pub fn raise(pid: i32) {
        let app = unsafe { AXUIElement::new_application(pid) };
        let yes = objc2_core_foundation::CFBoolean::new(true);
        unsafe {
            app.set_attribute_value(&CFString::from_str("AXFrontmost"), yes);
        }
    }
}

/// Keyboard events posted the way a keyboard does.
mod keys {
    use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation};

    fn post(code: u16, flags: CGEventFlags, text: Option<&str>) {
        post_to(None, code, flags, text);
    }

    /// `pid` posts to that process. `None` posts system-wide, the way a keyboard does.
    fn post_to(pid: Option<i32>, code: u16, flags: CGEventFlags, text: Option<&str>) {
        for down in [true, false] {
            let event = CGEvent::new_keyboard_event(None, code, down).expect("event");
            CGEvent::set_flags(Some(&event), flags);
            if let Some(text) = text {
                let units: Vec<u16> = text.encode_utf16().collect();
                unsafe {
                    CGEvent::keyboard_set_unicode_string(
                        Some(&event),
                        units.len() as _,
                        units.as_ptr(),
                    );
                }
            }
            match pid {
                Some(pid) => CGEvent::post_to_pid(pid, Some(&event)),
                None => CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event)),
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    pub fn type_text_to(pid: i32, text: &str) {
        for ch in text.chars() {
            let code = if ch == '\r' { 36 } else { 0 };
            post_to(
                Some(pid),
                code,
                CGEventFlags::empty(),
                Some(&ch.to_string()),
            );
        }
    }

    /// kVK_Delete `count` times, to that process.
    pub fn delete_to(pid: i32, count: usize) {
        for _ in 0..count {
            post_to(Some(pid), 51, CGEventFlags::empty(), None);
        }
    }

    /// kVK_ANSI_Grave with control.
    pub fn control_backtick() {
        post(50, CGEventFlags::MaskControl, None);
    }
}

#[path = "../../../crates/ptyra/tests/support/view.rs"]
mod view;

#[path = "../../../crates/ptyra/tests/support/attach.rs"]
mod attach;

#[path = "../../../crates/ptyra/tests/support/temp.rs"]
mod temp;

#[path = "../../test-support/ext.rs"]
mod ext;
