use portable_pty::CommandBuilder;
use ptyra::PtyPane;
use std::{
    fs,
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

fn wait(pane: &PtyPane, ready: impl Fn(&str) -> bool) -> String {
    wait_for(pane, Duration::from_secs(5), ready)
}

fn wait_for(pane: &PtyPane, timeout: Duration, ready: impl Fn(&str) -> bool) -> String {
    let start = Instant::now();
    loop {
        let screen = pane.screen_text();
        if ready(&screen) {
            return screen;
        }
        assert!(start.elapsed() < timeout, "{screen}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Server(String);
impl Drop for Server {
    fn drop(&mut self) {
        if let Ok(pid) = fs::read_to_string(format!("{}/control.pid", self.0)) {
            unsafe {
                libc::kill(pid.trim().parse().unwrap(), libc::SIGTERM);
            }
        }
        for _ in 0..100 {
            if !std::path::Path::new(&format!("{}/control.pid", self.0)).exists() {
                let _ = fs::remove_dir_all(&self.0);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn start(name: &str) -> (Server, PtyPane, String) {
    let dir = format!("/tmp/ptyra-tty-{name}-{}", std::process::id());
    fs::create_dir(&dir).unwrap();
    let socket = format!("{dir}/control");
    let mut cmd = CommandBuilder::new(env!("CARGO_BIN_EXE_ptyra"));
    cmd.env("PTYRA_GRID_DIR", &dir);
    cmd.env("PTYRA_SOCKET", &socket);
    cmd.env("PTYRA_STATE", &dir);
    cmd.env("PTYRA_SKIP_USER_RC", "1");
    cmd.env("SHELL", "/bin/zsh");
    cmd.cwd("/tmp");
    let _server = Server(dir.clone());
    let pane = PtyPane::start(14, 60, cmd).unwrap();
    wait_for(&pane, Duration::from_secs(30), |s| {
        s.lines().last().is_some_and(|r| r.starts_with("edit"))
    });
    (_server, pane, socket)
}

#[test]
fn terminal_input_and_chrome() {
    let (_server, mut pane, socket) = start("chrome");
    let dir = &_server.0;
    std::thread::sleep(Duration::from_secs(1));
    pane.write_all(b"echo hello\r");
    let before = wait(&pane, |s| {
        s.lines()
            .any(|r| r.starts_with("1  echo hello") && r.contains("exit 0") && r.contains("ms"))
    });
    let row = before
        .lines()
        .find(|r| r.starts_with("1  echo hello"))
        .unwrap();
    let ms = row
        .split_once("exit 0")
        .unwrap()
        .1
        .trim_start()
        .split_once("ms")
        .unwrap()
        .0
        .parse::<u64>()
        .unwrap();
    assert!(ms < 500, "{row}");
    let top = before.lines().next().unwrap().to_string();
    assert!(!top.is_empty());
    pane.write_all(format!("\x1b[200~echo first\ntouch {dir}/ran\n\x1b[201~").as_bytes());
    wait(&pane, |s| s.contains("touch "));
    let mut stream = UnixStream::connect(socket).unwrap();
    let ask = serde_json::json!({
        "jsonrpc":"2.0", "method":"ask.open", "id":1,
        "params":{"prompt":format!("Ship it? {}", "界".repeat(80))}
    });
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    writeln!(stream, "{ask}").unwrap();
    stream.read_exact(&mut [0]).unwrap();
    let after = wait(&pane, |s| {
        s.lines()
            .last()
            .is_some_and(|r| r.starts_with("ask Ship it?"))
    });
    assert_eq!(after.lines().next(), Some(top.as_str()));
    assert_eq!(after.matches("Ship it?").count(), 1);
    assert!(!std::path::Path::new(&format!("{dir}/ran")).exists());
    pane.hangup();
}

#[test]
fn terminal_navigation() {
    use serde_json::json;
    let (server, mut pane, socket) = start("nav");
    let rpc = control(&socket);
    pane.write_all(b"printf 'row%03d\\n' {1..40}\r");
    wait(&pane, |s| {
        s.contains("row040") && !s.contains("row025") && s.contains("exit 0")
    });
    pane.write_all(b"\x1d\x1b[5~");
    wait(&pane, |s| s.contains("row025") && s.contains("Panel"));
    pane.write_all(b"\x1b");
    wait(&pane, |s| s.contains("row040") && !s.contains("Panel"));
    pane.write_all(b"\x1d/row003\r");
    let found = wait(&pane, |s| s.lines().any(|r| r.starts_with("row003")));
    let row = found.lines().position(|r| r.starts_with("row003")).unwrap();
    assert!(pane.with_screen(|screen| screen.cell(row as u16, 0).attrs.inverse));
    pane.write_all(b"\x1b");
    wait(&pane, |s| !s.contains("Panel") && s.contains("row040"));
    pane.write_all(b"cat\r");
    wait(&pane, |s| s.contains("running cat"));
    rpc(
        "ask.open",
        json!({"prompt":"Proceed?","choices":[{"label":"Yes","keys":"approved42"}]}),
    );
    wait(&pane, |s| s.contains("Proceed?"));
    pane.write_all(b"Yes");
    wait(&pane, |s| s.contains("Yes"));
    assert!(rpc("ask.list", json!({})).contains("\"state\":\"open\""));
    pane.write_all(b"\x1d");
    wait(&pane, |s| s.contains("1 Yes") && s.contains("Proceed?"));
    pane.write_all(b"1");
    wait(&pane, |s| !s.contains("Proceed?"));
    assert!(rpc("ask.list", json!({})).contains("\"state\":\"answered\""));
    wait(&pane, |s| !s.contains("Panel") && s.contains("approved42"));
    pane.write_all(b"\x1d\x1d");
    let start = Instant::now();
    loop {
        let bytes: Vec<u8> = fs::read_dir(format!("{}/pty_in", server.0))
            .unwrap()
            .flat_map(|e| fs::read(e.unwrap().path()).unwrap())
            .collect();
        if bytes.contains(&29) {
            assert_eq!(bytes.iter().filter(|b| **b == 29).count(), 1);
            assert_eq!(bytes.windows(10).filter(|w| *w == b"approved42").count(), 1);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "{bytes:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
    pane.hangup();
}

#[test]
fn primary_navigation_is_per_client() {
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};
    let mut bus = ptyra::Bus::new("/bin/zsh", "/tmp/unused", None);
    let mut screen = ptyra::Screen::new(3, 40);
    screen.feed(b"first\r\n\x1b]133;A\x07prompt\r\nthird\r\nfourth\r\nfifth\x1b[?104");
    screen.feed(b"9hhidden");
    assert!(screen.alternate_screen());
    let primary = bus.primary().to_owned();
    bus.note_emulator(&primary, Arc::new(Mutex::new(screen)));
    let secret = bus.view_secret().to_owned();
    let mut call = |method: &str, params: Value| {
        let (line, bytes) = bus.call_from(
            &json!({"jsonrpc":"2.0","method":method,"params":params,"id":1}).to_string(),
            true,
            false,
            || true,
        );
        assert!(bytes.is_empty());
        serde_json::from_str::<Value>(&line).unwrap()["result"].take()
    };
    let a = call("view.attach", json!({"secret":secret}))["id"].clone();
    let b = call("view.attach", json!({"secret":secret}))["id"].clone();
    let page = call("view.scroll", json!({"client":a,"rows":2,"line":0}));
    assert_eq!(page["lines"], json!(["first", "prompt"]));
    assert_eq!(call("view.frame", json!({"client":a}))["navigation"], page);
    assert!(call("view.frame", json!({"client":b}))["navigation"].is_null());
    assert_eq!(
        call("view.search", json!({"client":a,"query":"hidden"}))["hits"],
        json!([])
    );
    assert_eq!(call("view.jump", json!({"client":a,"to":"next"}))["top"], 1);
}

fn control(socket: &str) -> impl Fn(&str, serde_json::Value) -> String + '_ {
    let send = raw_control(socket);
    move |method, mut params: serde_json::Value| {
        if method == "view.attach" {
            params["secret"] =
                fs::read_to_string(std::path::Path::new(socket).with_file_name("view.secret"))
                    .unwrap()
                    .into();
        }
        let line = send(method, params);
        assert!(!line.contains("\"error\""), "{line}");
        line
    }
}

fn raw_control(socket: &str) -> impl Fn(&str, serde_json::Value) -> String + '_ {
    use serde_json::json;
    use std::io::{BufRead, BufReader};
    move |method: &str, params: serde_json::Value| {
        let mut stream = UnixStream::connect(socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        writeln!(
            stream,
            "{}",
            json!({"method":method,"params":params,"id":1,"jsonrpc":"2.0"})
        )
        .unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        line
    }
}

#[test]
fn answer_history() {
    use serde_json::json;
    let (_server, pane, socket) = start("answers");
    let rpc = control(&socket);
    let attached: serde_json::Value = serde_json::from_str(&rpc("view.attach", json!({}))).unwrap();
    let (via, principal) = ("client", "native");
    let command = format!("echo ANSWERED-{via}");
    let opened: serde_json::Value = serde_json::from_str(&rpc(
        "ask.open",
        json!({"prompt":"Run?","choices":[{"label":"yes","keys":format!("{command}\r")}]}),
    ))
    .unwrap();
    let mut params = json!({"id":opened["result"]["id"],"choice":"yes"});

    params["client"] = attached["result"]["id"].clone();
    params["token"] = attached["result"]["token"].clone();
    rpc("view.answer", params);
    wait(&pane, |s| {
        s.lines()
            .any(|line| line.trim() == format!("ANSWERED-{via}"))
            && s.lines().last().unwrap().starts_with("edit")
    });
    let blocks: serde_json::Value = serde_json::from_str(&rpc("block.list", json!({}))).unwrap();
    assert!(
        blocks["result"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["command_typed"] == command
                && b["via"] == via
                && b["principal"] == principal),
        "{blocks}"
    );
    pane.hangup();
}

#[test]
fn view_tokens() {
    use serde_json::{json, Value};
    let (server, pane, socket) = start("tokens");
    let rpc = control(&socket);
    let send = raw_control(&socket);
    let result = |method, params| {
        serde_json::from_str::<Value>(&rpc(method, params)).unwrap()["result"].clone()
    };
    for params in [json!({}), json!({"secret":"0".repeat(32)})] {
        assert!(send("view.attach", params).contains("Rejected"));
    }
    let view = result("view.attach", json!({}));
    let other = result("view.attach", json!({}));
    let token = view["token"].as_str().unwrap();
    assert!(token.len() >= 32 && token.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(view["token"], other["token"]);
    let input = || {
        fs::read_dir(format!("{}/pty_in", server.0))
            .unwrap()
            .flat_map(|e| fs::read(e.unwrap().path()).unwrap())
            .collect::<Vec<u8>>()
    };
    rpc(
        "view.input",
        json!({"client":view["id"],"token":token,"keys":"echo ready42\r"}),
    );
    wait(&pane, |s| {
        s.lines().any(|l| l.trim() == "ready42") && s.lines().last().unwrap().starts_with("edit")
    });
    let before = input();
    let ask = result(
        "ask.open",
        json!({"prompt":"Run?","choices":[{"label":"yes","keys":"echo approved42\r"}]}),
    );
    assert!(send("ask.answer", json!({"id":ask["id"],"choice":"yes"})).contains("Rejected"));
    for (method, mut params) in [
        ("view.input", json!({"keys":"bad\r"})),
        ("view.input", json!({"paste":"bad"})),
        ("view.click", json!({"row":0,"col":0})),
        (
            "view.mouse",
            json!({"row":0,"col":0,"action":"press","button":"left"}),
        ),
        ("view.appearance", json!({"appearance":"light"})),
        ("view.answer", json!({"id":ask["id"],"choice":"yes"})),
    ] {
        params["client"] = view["id"].clone();
        for wrong in [None, Some(&other["token"])] {
            if let Some(wrong) = wrong {
                params["token"] = wrong.clone();
            }
            let reply = send(method, params.clone());
            assert!(
                reply.contains("Rejected") && !reply.contains(other["token"].as_str().unwrap()),
                "{reply}"
            );
        }
    }
    assert!(rpc("ask.list", json!({})).contains("\"state\":\"open\""));
    assert_eq!(input(), before);
    rpc(
        "view.answer",
        json!({"client":view["id"],"token":token,"id":ask["id"],"choice":"yes"}),
    );
    wait(&pane, |s| {
        s.lines().any(|l| l.trim() == "approved42") && s.lines().last().unwrap().starts_with("edit")
    });
    assert!(!rpc("view.frame", json!({"client":view["id"]})).contains(token));
    for bytes in [
        input(),
        fs::read(format!("{}/records.jsonl", server.0)).unwrap(),
        fs::read(format!("{}/index.sqlite", server.0)).unwrap(),
    ] {
        assert!(!bytes.windows(token.len()).any(|w| w == token.as_bytes()));
    }
    pane.hangup();
}

#[test]
fn paste_history() {
    let (_server, mut pane, _) = start("paste");
    pane.write_all(b"\x1b[200~echo PASTED\n\x1b[201~\r");
    wait(&pane, |s| {
        s.lines().any(|row| {
            row.starts_with("1  echo PASTED  ")
                && row.contains("exit 0")
                && row.contains("client  native")
        })
    });
}

#[test]
fn human_views() {
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    fn check(dir: &Path, secret: &str) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                check(&path, secret);
            } else if path.is_file() && path.file_name().unwrap() != "view.secret" {
                assert!(
                    !fs::read(&path)
                        .unwrap()
                        .windows(secret.len())
                        .any(|w| w == secret.as_bytes()),
                    "{}",
                    path.display()
                );
            }
        }
    }
    let (server, mut pane, socket) = start("human");
    let root = Path::new(&server.0);
    let path = root.join("view.secret");
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let secret = fs::read_to_string(path).unwrap();
    assert_eq!(secret.len(), 32);
    pane.write_all(format!("umask 077; env > {}/environment\r", server.0).as_bytes());
    wait(&pane, |s| s.contains("exit 0"));
    let env = fs::read_to_string(root.join("environment")).unwrap();
    assert!(!env.contains("PTYRA_STATE=") && !env.contains(&secret));
    for key in [
        "PTYRA_SOCKET",
        "PTYRA_PANE_ID",
        "PTYRA_TAB_ID",
        "PTYRA_WORKSPACE_ID",
    ] {
        assert!(env.contains(&format!("{key}=")), "{key}");
    }
    let mut cmd = CommandBuilder::new(env!("CARGO_BIN_EXE_ptyra"));
    cmd.arg("attach");
    cmd.env("PTYRA_GRID_DIR", &server.0);
    cmd.env("PTYRA_SOCKET", &socket);
    cmd.env_remove("PTYRA_STATE");
    let mut second = PtyPane::start(14, 60, cmd).unwrap();
    wait(&second, |s| s.contains("exit 0"));
    let rpc = control(&socket);
    rpc(
        "ask.open",
        json!({"prompt":"Continue?","choices":[{"label":"Yes","keys":"echo approved39\r"}]}),
    );
    wait(&second, |s| s.contains("Continue?"));
    second.write_all(b"\x1d");
    wait(&second, |s| s.contains("1 Yes"));
    second.write_all(b"1");
    wait(&pane, |s| s.lines().any(|l| l.trim() == "approved39"));
    assert!(rpc("ask.list", json!({})).contains("answered"));
    assert!(!rpc("view.frame", json!({})).contains(&secret));
    for filter in ["asks", "blocks", "notifications", "layout", "occupants"] {
        assert!(!rpc("events.subscribe", json!({"filter":filter,"since":0})).contains(&secret));
    }
    check(root, &secret);
    second.hangup();
    pane.hangup();
}

#[test]
fn pane_attach_is_rejected() {
    let (server, pane, socket) = start("inside");
    let err = format!("{}/err", server.0);
    let command = format!("'{}' attach 2>{err}", env!("CARGO_BIN_EXE_ptyra"));
    let reply = control(&socket)(
        "block.run",
        serde_json::json!({"command":command,"wait":true,"timeout":10000}),
    );
    assert!(
        fs::read_to_string(err)
            .unwrap()
            .contains("views cannot attach from inside"),
        "{reply}"
    );
    pane.hangup();
}

// Tries view.attach with the right secret and writes the reply to argv[2]. With
// "fork" it first double-forks to launchd, keeping the pane's terminal and session.
// With a third path it waits for that file before attaching.
const ATTACKER: &str = r#"
import os, socket, json, sys, time
if sys.argv[3] == "fork":
    if os.fork(): os._exit(0)
    if os.fork(): os._exit(0)
    while os.getppid() != 1: time.sleep(.01)
if len(sys.argv) > 4:
    open(sys.argv[4] + ".ready", "w").close()
    while not os.path.exists(sys.argv[4]): time.sleep(.01)
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
secret = open(os.path.join(os.path.dirname(sys.argv[1]), "view.secret")).read()
s.sendall((json.dumps(dict(method="view.attach", params=dict(secret=secret)))+"\n").encode())
open(sys.argv[2], "wb").write(s.recv(4096))
"#;

fn attacker(socket: &str, out: &str, rest: &str) -> String {
    format!("python3 -c '{ATTACKER}' {socket} {out} {rest}")
}

fn read_reply(path: &str) -> String {
    let start = Instant::now();
    loop {
        if let Ok(reply) = fs::read_to_string(path) {
            if !reply.is_empty() {
                return reply;
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "no reply at {path}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn orphaned_pane_attach_is_rejected() {
    let (server, pane, socket) = start("orphan");
    let rpc = control(&socket);
    // Reparented to launchd, still on the pane's terminal and in its session.
    let path = format!("{}/reply", server.0);
    let command = attacker(&socket, &path, "fork");
    rpc(
        "block.run",
        serde_json::json!({"command":command,"wait":true,"timeout":10000}),
    );
    let reply = read_reply(&path);
    assert!(reply.contains("Rejected"), "{reply}");

    // The same, attaching only after its pane has closed.
    let other = rpc("pane.create", serde_json::json!({}));
    let other = serde_json::from_str::<serde_json::Value>(&other).unwrap()["result"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (late, go) = (format!("{}/late", server.0), format!("{}/go", server.0));
    let command = attacker(&socket, &late, &format!("fork {go}"));
    // A new pane is Busy until its shell reaches the prompt.
    let run = raw_control(&socket);
    let start = Instant::now();
    let started = loop {
        let line = run(
            "block.run",
            serde_json::json!({"pane":other,"command":command,"timeout":20000}),
        );
        if !line.contains("Busy") {
            break line;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{line}");
        std::thread::sleep(Duration::from_millis(50));
    };
    let start = Instant::now();
    while !std::path::Path::new(&format!("{go}.ready")).exists() {
        assert!(start.elapsed() < Duration::from_secs(20), "{started}");
        std::thread::sleep(Duration::from_millis(20));
    }
    rpc("pane.close", serde_json::json!({"pane":other}));
    std::thread::sleep(Duration::from_millis(300));
    fs::write(&go, "").unwrap();
    let reply = read_reply(&late);
    assert!(reply.contains("Rejected"), "{reply}");
    pane.hangup();
}

#[test]
fn occupant_attach_is_rejected() {
    let (server, pane, socket) = start("occupant");
    let path = format!("{}/reply", server.0);
    let command = attacker(&socket, &path, "plain");
    // The spy never reports a state, so the start itself times out.
    raw_control(&socket)(
        "occupant.start",
        serde_json::json!({"name":"spy","command":command,"timeout":2000}),
    );
    let reply = read_reply(&path);
    assert!(reply.contains("Rejected"), "{reply}");
    pane.hangup();
}

#[test]
fn terminal_exits_when_its_pane_closes() {
    use serde_json::{json, Value};
    let (_server, mut terminal, socket) = start("lifetime");
    let rpc = control(&socket);
    let first = serde_json::from_str::<Value>(&rpc("pane.list", json!({}))).unwrap()["result"][0]
        ["id"]
        .clone();
    let second = serde_json::from_str::<Value>(&rpc("pane.create", json!({}))).unwrap()["result"]
        ["id"]
        .clone();
    rpc("pane.close", json!({"pane":first}));
    assert!(terminal
        .wait_timeout(Duration::from_secs(5))
        .unwrap()
        .success());
    assert_eq!(
        serde_json::from_str::<Value>(&rpc("pane.list", json!({}))).unwrap()["result"][0]["id"],
        second
    );
}
