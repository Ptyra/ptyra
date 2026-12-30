use desk_core::*;
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::Receiver,
        OnceLock,
    },
    time::{Duration, Instant},
};

struct Server(Location);
impl Server {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = PathBuf::from(format!(
            "/tmp/dc-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(Location {
            control: dir.join("c"),
            grid_dir: dir.clone(),
            state: dir,
        })
    }
    fn start(&self) -> Start {
        static BIN: OnceLock<PathBuf> = OnceLock::new();
        let bin = BIN.get_or_init(|| {
            // Prompts must not wait on whatever the developer's own rc files do.
            std::env::set_var("PTYRA_SKIP_USER_RC", "1");
            let build = std::process::Command::new("cargo")
                .args([
                    "build",
                    "-p",
                    "ptyra",
                    "--bin",
                    "ptyra",
                    "--message-format=json",
                ])
                .stderr(std::process::Stdio::inherit())
                .output()
                .unwrap();
            assert!(build.status.success());
            let bin = String::from_utf8(build.stdout)
                .unwrap()
                .lines()
                .find_map(|line| {
                    let message: serde_json::Value = serde_json::from_str(line).ok()?;
                    message["executable"].as_str().map(PathBuf::from)
                })
                .expect("Cargo did not report the ptyra binary");
            // Keep macOS first-launch checks outside the server startup deadline.
            #[cfg(target_os = "macos")]
            assert!(std::process::Command::new(&bin)
                .args(["hooks", "claude"])
                .output()
                .unwrap()
                .status
                .success());
            bin
        });
        find_or_start(&self.0, bin).unwrap()
    }
    fn session(&self) -> Session {
        assert_eq!(self.start(), Start::Started);
        Session::attach(&self.0).unwrap()
    }
    fn pid(&self) -> i32 {
        fs::read_to_string(self.0.state.join("c.pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }
    fn stop(&self) {
        let pid = self.pid();
        assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0)
    }
    fn request(&self, m: &str, p: Value) -> UnixStream {
        let mut s = UnixStream::connect(&self.0.control).unwrap();
        writeln!(
            s,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":m,"params":p})
        )
        .unwrap();
        s
    }
    fn call(&self, m: &str, p: Value) -> Value {
        let line = BufReader::new(self.request(m, p))
            .lines()
            .next()
            .unwrap()
            .unwrap();
        serde_json::from_str::<Value>(&line).unwrap()["result"].take()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        // A server that is exiting removes its socket, then its pid file: no pid means stopped.
        let pid = fs::read_to_string(self.0.state.join("c.pid"));
        if let Some(pid) = pid.ok().and_then(|pid| pid.trim().parse::<i32>().ok()) {
            unsafe { libc::kill(pid, libc::SIGTERM) };
            let until = Instant::now() + Duration::from_secs(2);
            while self.0.control.exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        fs::remove_dir_all(&self.0.state).unwrap();
    }
}
fn wait(rx: &Receiver<Update>, secs: u64, check: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let u = serde_json::to_value(
            rx.recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap(),
        )
        .unwrap();
        assert!(u.get("token").is_none());
        if let Some(secret) = u.get("secret") {
            assert!(
                secret.is_boolean(),
                "secret is the shown pane flag, not the attach secret"
            );
        }
        if check(&u) {
            return u;
        }
    }
}
#[test]
fn find_or_start_starts_then_attaches() {
    let s = Server::new();
    assert_eq!(s.start(), Start::Started);
    let pid = s.pid();
    assert_eq!(s.start(), Start::Attached);
    assert_eq!(pid, s.pid())
}
#[test]
fn session_shows_a_pane_and_types() {
    let s = Server::new();
    let v = s.session();
    let rx = v.updates();
    let pane = v.create_tab().unwrap();
    v.show(&pane).unwrap();
    wait(&rx, 8, |u| u["screen"]["pane"] == pane);
    v.send_keys("echo desk\r").unwrap();
    wait(&rx, 8, |u| {
        u["screen_rows"]["pane"] == pane
            && u["screen_rows"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| {
                    let r = &row["cells"];
                    r.as_array()
                        .unwrap()
                        .iter()
                        .map(|c| c["text"].as_str().unwrap())
                        .collect::<String>()
                        .contains("desk")
                })
    });
}
#[test]
fn answer_writes_declared_keys_once() {
    let s = Server::new();
    let v = s.session();
    let rx = v.updates();
    let a = s.call(
        "ask.open",
        json!({"prompt":"ok?","choices":[{"label":"Yes","keys":"ZZZ"}]}),
    );
    let id = a["id"].as_str().unwrap();
    wait(&rx, 5, |u| u["asks"][0]["id"] == id);
    v.send_keys("Yes").unwrap();
    v.answer(id, "Yes").unwrap();
    assert!(v.answer(id, "Yes").is_err());
    wait(&rx, 5, |u| u["asks"] == json!([]));
    let bytes = fs::read(s.0.state.join("pty_in/000000")).unwrap();
    assert_eq!(bytes.windows(3).filter(|w| *w == b"ZZZ").count(), 1)
}
#[test]
fn unknown_agent_stays_unknown() {
    let s = Server::new();
    let v = s.session();
    let rx = v.updates();
    let pane = s.call("pane.list", json!({}))[0]["id"].clone();
    let ready = s.call(
        "pane.wait_for",
        json!({"pane":pane,"until":"prompt","timeout":10000}),
    );
    assert_eq!(ready["ready"], true, "{ready}");
    let _pending = s.request(
        "occupant.start",
        json!({"pane":pane,"name":"agent","command":"sleep 10","timeout":5000}),
    );
    wait(&rx, 5, |u| {
        u["agents"][0]["name"] == "agent" && u["agents"][0]["state"] == "unknown"
    });
}
#[test]
fn dropping_session_leaves_shells_running() {
    let s = Server::new();
    drop(s.session());
    assert!(!s
        .call("pane.list", json!({}))
        .as_array()
        .unwrap()
        .is_empty())
}
#[test]
fn mismatched_proto_is_reported() {
    assert_eq!(
        stub_hello(json!({"proto":99})),
        Start::Mismatch { server: 99, app: 1 }
    );
    // A real server on another proto refuses the hello and does not say its own.
    assert_eq!(
        stub_hello(json!({"error":"ProtocolMismatch"})),
        Start::Mismatch { server: 0, app: 1 }
    );
    assert!(matches!(
        stub_hello(json!({"error":"Rejected"})),
        Start::Refused(_)
    ));
}
// A starting server listens before it can answer, so an unanswered hello is asked again.
#[test]
fn slow_first_hello_is_retried() {
    let s = Server::new();
    let _c = UnixListener::bind(&s.0.control).unwrap();
    let id = u32::MAX;
    fs::write(s.0.state.join("c.pid"), id.to_string()).unwrap();
    let g = UnixListener::bind(s.0.grid_dir.join(format!("ptyra-{id}.grid.sock"))).unwrap();
    std::thread::spawn(move || {
        let _unanswered = g.accept().unwrap();
        let (mut sock, _) = g.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&sock).read_line(&mut line).unwrap();
        writeln!(sock, "{}", json!({"proto":1})).unwrap()
    });
    assert_eq!(s.start(), Start::Attached);
}
fn stub_hello(reply: Value) -> Start {
    let s = Server::new();
    let _c = UnixListener::bind(&s.0.control).unwrap();
    // The stub has no process. Use a grid id that Drop cannot parse as a signed pid.
    let id = u32::MAX;
    fs::write(s.0.state.join("c.pid"), id.to_string()).unwrap();
    let g = UnixListener::bind(s.0.grid_dir.join(format!("ptyra-{id}.grid.sock"))).unwrap();
    std::thread::spawn(move || {
        let (mut sock, _) = g.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&sock).read_line(&mut line).unwrap();
        writeln!(sock, "{reply}").unwrap()
    });
    s.start()
}
#[test]
fn server_exit_reports_down() {
    let s = Server::new();
    let v = s.session();
    let rx = v.updates();
    wait(&rx, 5, |u| u["status"]["server"] == "running");
    s.stop();
    wait(&rx, 2, |u| u["status"]["server"] == "down");
    let until = Instant::now() + Duration::from_secs(2);
    while s.0.control.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!s.0.control.exists())
}
#[test]
fn shown_pane_secret_follows_echo() {
    let s = Server::new();
    let v = s.session();
    let rx = v.updates();
    // Keys typed before the shell's first prompt can be flushed by the shell's startup.
    let pane = s.call("pane.list", json!({}))[0]["id"].clone();
    let ready = s.call(
        "pane.wait_for",
        json!({"pane":pane,"until":"prompt","timeout":10000}),
    );
    assert_eq!(ready["ready"], true, "{ready}");
    wait(&rx, 5, |u| u["status"]["server"] == "running");
    // Hold canonical input open before the shell returns to its raw-mode editor.
    v.send_keys("stty -echo; read -r answer; stty echo\r")
        .unwrap();
    wait(&rx, 5, |u| u["secret"] == true);
    v.send_keys("\r").unwrap();
    wait(&rx, 5, |u| u["secret"] == false);
}
#[test]
fn long_socket_path() {
    let mut s = Server::new();
    s.0.control = s.0.state.join("x".repeat(108));
    assert!(find_or_start(&s.0, &s.0.control)
        .unwrap_err()
        .to_string()
        .contains("too long"))
}
#[test]
fn frame_status_edit_yields_editor_text() {
    assert_eq!(
        editor_from_status("edit echo hi"),
        Some("echo hi".to_string())
    );
    assert_eq!(editor_from_status("edit"), Some(String::new()));
    assert_eq!(editor_from_status("edit  exit 0"), Some(String::new()));
    assert_eq!(editor_from_status("running echo hi"), None);
    assert_eq!(editor_from_status("raw"), None);
}
#[test]
fn typing_at_prompt_puts_pending_text_on_the_update() {
    let s = Server::new();
    let v = s.session();
    let rx = v.updates();
    let pane = s.call("pane.list", json!({}))[0]["id"].clone();
    let ready = s.call(
        "pane.wait_for",
        json!({"pane":pane,"until":"prompt","timeout":10000}),
    );
    assert_eq!(ready["ready"], true, "{ready}");
    wait(&rx, 8, |u| u["editor"] == "");
    v.send_keys("echo hi").unwrap();
    wait(&rx, 8, |u| u["editor"] == "echo hi");
}
fn first_pane(s: &Server) -> String {
    s.call("pane.list", json!({}))[0]["id"]
        .as_str()
        .unwrap()
        .to_string()
}
fn wait_prompt(s: &Server, pane: &str) {
    let ready = s.call(
        "pane.wait_for",
        json!({"pane":pane,"until":"prompt","timeout":10000}),
    );
    assert_eq!(ready["ready"], true, "{ready}");
}
fn split_right(s: &Server) -> (String, String) {
    let p1 = first_pane(s);
    wait_prompt(s, &p1);
    let p2 = s.call("pane.split", json!({"pane":p1,"direction":"right"}))["id"]
        .as_str()
        .unwrap()
        .to_string();
    wait_prompt(s, &p2);
    (p1, p2)
}
fn live_text(s: &Server, pane: &str) -> String {
    s.call(
        "pane.read",
        json!({"pane":pane,"target":"live","max_bytes":8192}),
    )["text"]
        .as_str()
        .unwrap_or("")
        .to_string()
}
fn commands(s: &Server, pane: &str) -> Vec<String> {
    s.call("block.list", json!({"pane":pane}))
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["command_typed"].as_str().map(str::to_string))
        .collect()
}
fn wait_until(secs: u64, mut check: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("condition not met in {secs}s");
}
fn wait_size(s: &Server, session: &Session, pane: &str, expect: &str) {
    wait_until(8, || {
        wait_prompt(s, pane);
        session.send_keys("stty size\r").unwrap();
        wait_prompt(s, pane);
        live_text(s, pane).contains(expect)
    });
}
fn two_tiles(
    s: &Server,
) -> (
    String,
    String,
    Session,
    Session,
    Receiver<Update>,
    Receiver<Update>,
) {
    assert_eq!(s.start(), Start::Started);
    let (p1, p2) = split_right(s);
    let a = Session::attach(&s.0).unwrap();
    let b = Session::attach(&s.0).unwrap();
    let rx_a = a.updates();
    let rx_b = b.updates();
    a.show(&p1).unwrap();
    b.show(&p2).unwrap();
    wait(&rx_a, 8, |u| u["shown"] == p1);
    wait(&rx_b, 8, |u| u["shown"] == p2);
    (p1, p2, a, b, rx_a, rx_b)
}
#[test]
fn one_stream_for_all_tiles() {
    let s = Server::new();
    let (_, p2, _a, _b, _rx_a, _rx_b) = two_tiles(&s);
    let mut stream = Notifications::open(&s.0).unwrap();
    let ask = s.call("ask.open", json!({"pane":p2,"prompt":"Ship it?"}));
    let mut notes = Vec::new();
    wait_until(2, || {
        notes = stream.poll().unwrap();
        !notes.is_empty()
    });
    assert_eq!(
        notes,
        [json!({"kind":"ask","pane":p2,"ask":ask["id"],"prompt":"Ship it?"})]
    );
    assert!(stream.poll().unwrap().is_empty());
    assert!(Notifications::open(&s.0)
        .unwrap()
        .poll()
        .unwrap()
        .is_empty());
}
#[test]
fn poller_resets_after_a_server_restart() {
    let s = Server::new();
    assert_eq!(s.start(), Start::Started);
    let mut stream = Notifications::open(&s.0).unwrap();
    s.call("ask.open", json!({"prompt":"Before?"}));
    assert_eq!(stream.poll().unwrap()[0]["prompt"], "Before?");
    s.stop();
    wait_until(2, || !s.0.state.join("c.pid").exists());
    assert!(stream.poll().is_err());

    assert_eq!(s.start(), Start::Started);
    let mut stream = Notifications::open(&s.0).unwrap();
    assert!(stream.poll().unwrap().is_empty());
    s.call("ask.open", json!({"prompt":"After?"}));
    let notes = stream.poll().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["prompt"], "After?");
}
#[test]
fn poller_resumes_at_a_lower_cursor() {
    let s = Server::new();
    let listener = UnixListener::bind(&s.0.control).unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut lines = BufReader::new(socket.try_clone().unwrap()).lines();
        for (since, result) in [
            (None, json!({"cursor":10,"snapshot":[]})),
            (Some(10), json!({"cursor":1,"events":[]})),
            (
                Some(1),
                json!({"cursor":2,"events":[{"id":2,"kind":"notifications","body":{"kind":"done","pane":"p1","name":"agent"}}]}),
            ),
        ] {
            let request: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
            assert_eq!(request["params"]["since"].as_u64(), since);
            writeln!(socket, "{}", json!({"result":result})).unwrap();
        }
    });
    let mut stream = Notifications::open(&s.0).unwrap();
    assert!(stream.poll().unwrap().is_empty());
    assert_eq!(stream.poll().unwrap()[0]["kind"], "done");
    server.join().unwrap();
}
#[test]
fn each_tile_sizes_its_pane() {
    let s = Server::new();
    let (p1, p2, a, b, _rx_a, _rx_b) = two_tiles(&s);
    a.resize(30, 80).unwrap();
    b.resize(30, 40).unwrap();
    wait_size(&s, &a, &p1, "30 80");
    wait_size(&s, &b, &p2, "30 40");
}
#[test]
fn scroll_reads_previous_output_and_releases_the_snapshot() {
    let s = Server::new();
    let v = s.session();
    let pane = first_pane(&s);
    wait_prompt(&s, &pane);
    v.send_keys("printf '\\033[38;2;12;34;56;44mRED\\033[0m\\n'; seq 120\r")
        .unwrap();
    wait_until(8, || {
        live_text(&s, &pane)
            .lines()
            .any(|line| line.trim() == "120")
    });
    wait_prompt(&s, &pane);
    let bottom = v.scroll(10, 0).unwrap();
    let first = v.scroll(10, -200).unwrap();
    assert_eq!(first["top"], 0);
    assert!(first["lines"].as_array().unwrap().contains(&json!("2")));
    let row = first["lines"]
        .as_array()
        .unwrap()
        .iter()
        .position(|line| line == "RED")
        .unwrap();
    let run = &first["styles"][row][0];
    assert_eq!(run["fg"], json!([12, 34, 56]));
    assert!(run["bg"].is_array());
    assert_eq!(run["end"], 3);
    assert_eq!(v.scroll(10, 200).unwrap(), bottom);
    assert!(v.scroll(0, 0).unwrap().is_null());
    drop(v);
    for _ in 0..2 {
        s.stop();
        wait_until(4, || !s.0.state.join("c.pid").exists());
        let restored = s.session();
        wait_prompt(&s, &pane);
        let page = restored.scroll(200, -200).unwrap();
        let lines = page["lines"].as_array().unwrap();
        assert_eq!(lines.iter().filter(|line| *line == "RED").count(), 1);
        assert_eq!(page["styles"][row][0], *run);
        assert!(!live_text(&s, &pane).contains("RED"));
    }
}
#[test]
fn secondary_prompt_shows_typing_after_interrupt() {
    let s = Server::new();
    let (_, pane, a, b, _rx_a, rx) = two_tiles(&s);
    // The old prompt can still satisfy pane.wait_for until the shell handles Ctrl+C.
    b.send_keys("\x03").unwrap();
    wait_until(8, || {
        live_text(&s, &pane)
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count()
            >= 2
    });
    wait_prompt(&s, &pane);
    a.send_keys("primary").unwrap();
    // The screen can show the new prompt before the server takes its marks, and those marks
    // reset the editor, so keys typed in between are dropped as a real terminal drops typeahead
    // across Ctrl+C. Type again while the editor has not shown them.
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        b.send_keys("pwd").unwrap();
        let retry = Instant::now() + Duration::from_secs(1);
        while let Ok(u) = rx.recv_timeout(retry.saturating_duration_since(Instant::now())) {
            let u = serde_json::to_value(u).unwrap();
            if u["shown"] == pane && u["editor"].as_str().is_some_and(|e| e.contains("pwd")) {
                return;
            }
        }
    }
    panic!("typing never showed in the editor after Ctrl+C");
}
#[test]
fn tile_keys_reach_only_their_pane() {
    let s = Server::new();
    let (p1, p2, a, b, _rx_a, _rx_b) = two_tiles(&s);
    a.send_keys("echo only-a\r").unwrap();
    b.send_keys("echo only-b\r").unwrap();
    wait_until(8, || {
        commands(&s, &p1).iter().any(|c| c == "echo only-a")
            && commands(&s, &p2).iter().any(|c| c == "echo only-b")
    });
    let a_cmds = commands(&s, &p1);
    let b_cmds = commands(&s, &p2);
    assert!(a_cmds.iter().any(|c| c == "echo only-a"), "{a_cmds:?}");
    assert!(!a_cmds.iter().any(|c| c == "echo only-b"), "{a_cmds:?}");
    assert!(b_cmds.iter().any(|c| c == "echo only-b"), "{b_cmds:?}");
    assert!(!b_cmds.iter().any(|c| c == "echo only-a"), "{b_cmds:?}");
}
#[test]
fn second_client_does_not_resize_a_tiled_pane() {
    let s = Server::new();
    let (p1, _p2, a, _b, _rx_a, _rx_b) = two_tiles(&s);
    a.resize(30, 80).unwrap();
    wait_size(&s, &a, &p1, "30 80");
    let c = Session::attach(&s.0).unwrap();
    let rx_c = c.updates();
    c.show(&p1).unwrap();
    wait(&rx_c, 8, |u| u["shown"] == p1);
    c.resize(10, 20).unwrap();
    wait_size(&s, &a, &p1, "30 80");
    assert!(
        !live_text(&s, &p1).contains("10 20"),
        "{}",
        live_text(&s, &p1)
    );
}
#[test]
fn names_survive_restart_and_leave_ids_unchanged() {
    let s = Server::new();
    let v = s.session();
    let pane = first_pane(&s);
    let tab = s.call("pane.list", json!({}))[0]["tab"]
        .as_str()
        .unwrap()
        .to_owned();
    let workspace = s.call("workspace.list", json!({}))[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    v.rename("workspace", &workspace, "Projects").unwrap();
    assert!(v.rename("workspace", "missing", "Other").is_err());
    assert!(v.rename("workspace", &workspace, "  ").is_err());
    assert_eq!(s.call("workspace.list", json!({}))[0]["name"], "Projects");
    v.rename("tab", &tab, "Backend").unwrap();
    v.rename("pane", &pane, "API logs").unwrap();
    assert!(v.rename("pane", &pane, "  ").is_err());
    assert!(v.rename("pane", "missing", "Other").is_err());
    s.stop();
    wait_until(4, || !s.0.state.join("c.pid").exists());
    let restored = s.session();
    let rx = restored.updates();
    wait(&rx, 8, |u| {
        let t = &u["tree"][0]["tabs"][0];
        u["tree"][0]["workspace"] == workspace
            && u["tree"][0]["name"] == "Projects"
            && t["id"] == tab
            && t["title"] == "Backend"
            && t["panes"][0]["id"] == pane
            && t["panes"][0]["title"] == "API logs"
    });
}
#[test]
fn tree_carries_tiles() {
    let s = Server::new();
    let v = s.session();
    let rx = v.updates();
    wait(&rx, 8, |u| u["status"]["server"] == "running");
    let (p1, p2) = split_right(&s);
    wait(&rx, 8, |u| {
        let tiles = &u["tree"][0]["tabs"][0]["tiles"];
        tiles["dir"] == "right"
            && tiles["groups"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|g| g.as_array().into_iter().flatten())
                .any(|id| id == &p1)
            && tiles["groups"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|g| g.as_array().into_iter().flatten())
                .any(|id| id == &p2)
    });
}

#[test]
fn worktree_split_create_reject_close_and_restart() {
    let s = Server::new();
    let repo = s.0.state.join("repo");
    fs::create_dir(&repo).unwrap();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git")
            .current_dir(&repo)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "core.hooksPath=/dev/null"
            ])
            .args(args)
            .output()
            .unwrap()
            .status
            .success())
    };
    git(&["init"]);
    git(&["commit", "--allow-empty", "-m", "initial"]);
    git(&["branch", "existing"]);
    let v = s.session();
    let root = first_pane(&s);
    wait_prompt(&s, &root);
    let make = |method: &str, branch: &str| {
        s.call(
            method,
            json!({"pane":root,"direction":"right","worktree":{"branch":branch}}),
        )
    };
    v.send_keys(&format!("cd {}\r", s.0.state.display()))
        .unwrap();
    wait_until(6, || live_text(&s, &root).contains("dc-"));
    assert!(make("pane.split", "outside").is_null());
    v.send_keys(&format!("cd {}\r", repo.display())).unwrap();
    wait_until(6, || {
        s.call("pane.list", json!({}))[0]["cwd"]
            .as_str()
            .is_some_and(|p| p.ends_with("/repo"))
    });
    assert!(make("pane.split", "../bad").is_null());
    fs::create_dir_all(s.0.state.join("repo.worktrees/taken")).unwrap();
    assert!(make("pane.split", "taken").is_null());
    assert_eq!(s.call("pane.list", json!({})).as_array().unwrap().len(), 1);
    let split = make("pane.split", "feature/demo");
    let id = split["id"].as_str().unwrap();
    wait_prompt(&s, id);
    let path =
        s.0.state
            .join("repo.worktrees/feature/demo")
            .canonicalize()
            .unwrap();
    let check = |view: &Session| {
        let rx = view.updates();
        wait(&rx, 8, |u| {
            u["tree"][0]["tabs"][0]["panes"]
                .as_array()
                .is_some_and(|panes| {
                    panes.iter().any(|p| {
                        p["id"] == id
                            && p["branch"] == "feature/demo"
                            && p["worktree"] == path.to_str().unwrap()
                    })
                })
        });
    };
    let existing = make("pane.create", "existing");
    let other = existing["id"].as_str().unwrap();
    wait_prompt(&s, other);
    v.close_pane(other).unwrap();
    assert!(s.0.state.join("repo.worktrees/existing/.git").exists());
    git(&["show-ref", "--verify", "refs/heads/existing"]);
    s.stop();
    wait_until(5, || !s.0.state.join("c.pid").exists());
    let restarted = s.session();
    wait_prompt(&s, id);
    check(&restarted);
    restarted.show(id).unwrap();
    restarted.send_keys("git branch --show-current\r").unwrap();
    wait_until(6, || live_text(&s, id).contains("feature/demo"));
}

#[test]
fn stop_uses_the_listening_peer() {
    let server = Server::new();
    assert!(stop_server(&server.0).is_err());
    let session = server.session();
    assert_eq!(
        session.server_version.as_deref(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    stop_server(&server.0).unwrap();
    assert!(UnixStream::connect(&server.0.control).is_err());
    assert!(stop_server(&server.0).is_err());
}

#[test]
fn a_view_reads_the_whole_reply() {
    let s = Server::new();
    let session = s.session();
    let pane = first_pane(&s);
    wait_prompt(&s, &pane);
    let file = s.0.state.join("token");
    s.call(
        "block.run",
        json!({"pane":pane, "command":format!("printf %s \"$PTYRA_REPORT\" > {}", file.display()), "wait":false}),
    );
    wait_until(10, || {
        fs::read_to_string(&file).is_ok_and(|t| !t.is_empty())
    });
    let token = fs::read_to_string(&file).unwrap();
    assert!(session.pane_reply(&pane).is_err());
    let text = format!("  **raw**\n{}\n", "\u{754c}".repeat(150_000));
    s.call(
        "agent.event",
        json!({"token":token, "kind":"reply", "text":text}),
    );
    assert_eq!(session.pane_reply(&pane).unwrap(), text);
}
