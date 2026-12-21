//! M29: an ssh the server starts carries shell integration. The user's own ssh stays raw.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ptyra::integrate::remote_command;
use ptyra::{Bus, Layout, PtyPane};

/// Runs the bootstrap the way the remote login shell would, without ssh.
fn run_bootstrap(shell: &str, home: &Path, tmp: &Path, skip_rc: bool) -> (String, PtyPane) {
    let script = format!(
        "unset ZDOTDIR; HOME='{}' TMPDIR='{}' SHELL='{shell}' {}",
        home.display(),
        tmp.display(),
        remote_command(skip_rc, "m34nonce", "m44report")
    );
    let mut pane = PtyPane::spawn(24, 80, &script);
    let mut seen = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        seen.extend(pane.take_output());
        let text = String::from_utf8_lossy(&seen);
        if text.contains("\x1b]133;B") || text.contains("raw-ready") {
            break;
        }
        if shell.ends_with("/sh") && (text.ends_with("$ ") || text.ends_with("# ")) {
            pane.write_all(b"echo raw-ready\n");
        }
        thread::sleep(Duration::from_millis(50));
    }
    (String::from_utf8_lossy(&seen).into_owned(), pane)
}

fn exit_and_wait(pane: &mut PtyPane) {
    pane.write_all(b"exit\n");
    assert!(
        pane.wait_timeout(Duration::from_secs(30)).is_some(),
        "the remote shell did not exit"
    );
}

fn leftovers(tmp: &Path) -> Vec<String> {
    fs::read_dir(tmp)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.starts_with("ptyra."))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn the_bootstrap_hooks_zsh_and_bash_and_cleans_up() {
    for shell in ["/bin/zsh", "/bin/bash"] {
        let dir = scratch(&format!("boot-{}", shell.rsplit('/').next().unwrap()));
        let home = dir.join("home");
        let tmp = dir.join("tmp");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&tmp).unwrap();
        let zshrc = "echo user-rc-loaded\n";
        fs::write(home.join(".zshrc"), zshrc).unwrap();
        fs::write(home.join(".bash_profile"), "echo user-rc-loaded\n").unwrap();

        let (seen, mut pane) = run_bootstrap(shell, &home, &tmp, false);
        assert!(
            seen.contains("\x1b]133;A"),
            "{shell}: no prompt marker: {seen:?}"
        );
        assert!(
            seen.contains("\x1b]7;file://"),
            "{shell}: no OSC 7: {seen:?}"
        );
        assert!(
            seen.contains("user-rc-loaded"),
            "{shell}: rc not sourced: {seen:?}"
        );
        assert_eq!(
            fs::read_to_string(home.join(".zshrc")).unwrap(),
            zshrc,
            "{shell}: rc edited"
        );
        assert_eq!(leftovers(&tmp).len(), 1, "{shell}: hooks dir while running");
        // M34: the remote shell reports the command with the nonce the bootstrap carried.
        pane.write_all(b"echo m34-remote\n");
        let mut more = String::new();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) && !more.contains("\x1b]133;D") {
            more.push_str(&String::from_utf8_lossy(&pane.take_output()));
            thread::sleep(Duration::from_millis(50));
        }
        assert!(
            more.contains("\x1b]633;E;echo m34-remote;m34nonce\x07"),
            "{shell}: no verified report: {more:?}"
        );
        exit_and_wait(&mut pane);
        assert!(leftovers(&tmp).is_empty(), "{shell}: {:?}", leftovers(&tmp));
    }
}

#[test]
fn skip_user_rc_reaches_the_remote_shell() {
    let dir = scratch("skip");
    let home = dir.join("home");
    let tmp = dir.join("tmp");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&tmp).unwrap();
    fs::write(home.join(".zshrc"), "echo user-rc-loaded\n").unwrap();
    let (seen, mut pane) = run_bootstrap("/bin/zsh", &home, &tmp, true);
    assert!(seen.contains("\x1b]133;A"), "{seen:?}");
    assert!(!seen.contains("user-rc-loaded"), "{seen:?}");
    exit_and_wait(&mut pane);
}

#[test]
fn an_unsupported_shell_stays_raw() {
    let dir = scratch("plain");
    let home = dir.join("home");
    let tmp = dir.join("tmp");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&tmp).unwrap();
    let (seen, mut pane) = run_bootstrap("/bin/sh", &home, &tmp, true);
    assert!(seen.contains("raw-ready"), "{seen:?}");
    assert!(!seen.contains("\x1b]133;"), "{seen:?}");
    assert!(leftovers(&tmp).is_empty(), "{:?}", leftovers(&tmp));
    exit_and_wait(&mut pane);
}

#[test]
fn ssh_args_are_validated_and_saved() {
    let mut bus = Bus::open();
    for bad in [r#"[]"#, r#""host""#, r#"["-p",""]"#, r#"[1]"#] {
        let (out, _) = bus.call(
            &format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"pane.create","params":{{"ssh":{bad}}}}}"#
            ),
            false,
            false,
        );
        assert!(out.contains("Rejected"), "{bad}: {out}");
    }
    let (out, _) = bus.call(
        r#"{"jsonrpc":"2.0","id":2,"method":"pane.create","params":{"ssh":["-p","2222","me@box"]}}"#,
        false,
        false,
    );
    let created = id_of(&out);
    let record = bus.record(&created).expect("record");
    assert_eq!(
        record.ssh,
        Some(vec!["-p".into(), "2222".into(), "me@box".into()])
    );

    let (out, _) = bus.call(
        &format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"pane.split","params":{{"pane":"{created}","direction":"below","ssh":["other"]}}}}"#
        ),
        false,
        false,
    );
    let split = id_of(&out);
    assert_eq!(bus.record(&split).unwrap().ssh, Some(vec!["other".into()]));

    let dir = scratch("layout");
    let path = dir.join("layout.json");
    let mut layout = Layout::open("zsh", "/tmp/t.sock", None, true);
    let pane = layout.create_pane(None).unwrap();
    layout.set_ssh(&pane, vec!["me@box".into()]);
    layout.save(&path).unwrap();
    let loaded = Layout::load(&path).unwrap();
    assert_eq!(
        loaded.record(&pane).unwrap().ssh,
        Some(vec!["me@box".into()])
    );
}

#[test]
fn a_server_started_ssh_runs_blocks_on_the_remote_shell() {
    let Some(sshd) = Sshd::start() else {
        eprintln!("skipped: /usr/sbin/sshd or ssh-keygen is not available");
        return;
    };
    let dir = scratch("e2e");
    let state = dir.join("state");
    let socket = format!(
        "{}/ptyra-m29-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(&shell, "#!/bin/sh\nsleep 120\n").unwrap();
    let mut perms = fs::metadata(&shell).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).unwrap();
    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("SHELL", &shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &socket)
        .env("PTYRA_STATE", &state)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve");
    let _keep = Reap(server);
    wait_until(|| Path::new(&socket).exists(), "socket", 15);

    let args = serde_json::to_string(&sshd.args()).unwrap();
    let created = rpc(&socket, "pane.create", &format!(r#"{{"ssh":{args}}}"#));
    let pane = id_of(&created);

    // The remote shell reaches a prompt through its own OSC 133. A block takes the lease,
    // and the next prompt arrives over ssh after D, so each run retries until it is taken.
    let run = |command: &str, wait: bool| {
        let params = serde_json::json!({
            "pane": pane, "command": command, "wait": wait, "timeout": 20000,
        });
        let mut ran = String::new();
        wait_until(
            || {
                ran = rpc(&socket, "block.run", &params.to_string());
                ran.contains("\"result\"")
            },
            &format!("block.run {command}"),
            30,
        );
        ran
    };
    let release = || rpc(&socket, "input.release", &format!(r#"{{"pane":"{pane}"}}"#));
    let get = |id: &str| {
        rpc(
            &socket,
            "block.get",
            &format!(r#"{{"id":"{id}","output":{{"mode":"head","max_bytes":4096}}}}"#),
        )
    };

    let ran = run("echo remote-$((6*7))", true);
    assert!(ran.contains("\"exit_code\":0"), "{ran}");
    let got = get(&id_of(&ran));
    assert!(got.contains("remote-42"), "{got}");
    let host = Command::new("hostname").output().unwrap();
    let host = String::from_utf8_lossy(&host.stdout).trim().to_string();
    assert!(
        got.contains(&format!("\"host\":\"{host}")),
        "host {host} from OSC 7: {got}"
    );
    release();

    // A full-screen program on the remote owns the screen, and its block is fullscreen.
    let full = run(
        "printf '\\033[?1049h'; sleep 2; printf '\\033[?1049l'",
        true,
    );
    assert!(full.contains("\"fullscreen\":true"), "{full}");
    release();

    // An ssh drop aborts the live block.
    let long = run("sleep 30", false);
    let long_id = id_of(&long);
    sshd.kill_clients();
    wait_until(
        || get(&long_id).contains("\"state\":\"aborted\""),
        "the dropped block is aborted",
        30,
    );
}

/// A private, unprivileged sshd on 127.0.0.1 with throwaway keys.
struct Sshd {
    dir: PathBuf,
    port: u16,
    child: Child,
}

impl Sshd {
    fn start() -> Option<Self> {
        if !Path::new("/usr/sbin/sshd").exists() {
            return None;
        }
        let dir = scratch("sshd");
        for key in ["host_key", "user_key"] {
            let ok = Command::new("ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                .arg(dir.join(key))
                .status()
                .ok()?
                .success();
            if !ok {
                return None;
            }
        }
        fs::copy(dir.join("user_key.pub"), dir.join("authorized_keys")).ok()?;
        let port = TcpListener::bind("127.0.0.1:0")
            .ok()?
            .local_addr()
            .ok()?
            .port();
        let config = format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\nPidFile {}\nUsePAM no\nStrictModes no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n",
            dir.join("host_key").display(),
            dir.join("authorized_keys").display(),
            dir.join("sshd.pid").display(),
        );
        fs::write(dir.join("sshd_config"), config).ok()?;
        let child = Command::new("/usr/sbin/sshd")
            .arg("-D")
            .arg("-f")
            .arg(dir.join("sshd_config"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let sshd = Self { dir, port, child };
        let start = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            if start.elapsed() > Duration::from_secs(10) {
                return None;
            }
            thread::sleep(Duration::from_millis(50));
        }
        Some(sshd)
    }

    fn args(&self) -> Vec<String> {
        [
            "-F",
            "/dev/null",
            "-p",
            &self.port.to_string(),
            "-i",
            &self.dir.join("user_key").display().to_string(),
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "BatchMode=yes",
            "-o",
            "StrictHostKeyChecking=no",
            "-o",
            &format!("UserKnownHostsFile={}", self.dir.join("known").display()),
            "127.0.0.1",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect()
    }

    /// Kills the local ssh clients this test started, found by this sshd's unique port.
    fn kill_clients(&self) {
        let out = Command::new("ps")
            .args(["-Ao", "pid=,command="])
            .output()
            .unwrap();
        let port = format!("-p {} ", self.port);
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let line = line.trim_start();
            let (pid, command) = line.split_once(' ').unwrap_or(("", ""));
            if command.starts_with("ssh ") && command.contains(&port) {
                let _ = Command::new("kill").args(["-9", pid]).status();
            }
        }
    }
}

impl Drop for Sshd {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        let _ = self.child.wait();
    }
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
    let dir = temp::dir().join(format!("ptyra-m29-{name}-{}", std::process::id()));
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

#[path = "support/temp.rs"]
mod temp;
