use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn closing_the_view_leaves_the_shell_and_a_new_view_sees_it() {
    let dir = scratch("detach");
    let socket = format!(
        "{}/ptyra-m15-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let marker = dir.join("hup");
    let ready = dir.join("ready");
    let shell_pid = dir.join("shell.pid");
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        "#!/bin/sh\ntrap 'echo hup > \"$PTYRA_HUP\"' HUP\necho $$ > \"$PTYRA_SHELL_PID\"\necho ready > \"$PTYRA_READY\"\necho m15-shell\nsleep 60\n",
    )
    .expect("shell");
    let mut perms = fs::metadata(&shell).expect("shell meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");

    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("PTYRA_STATE", temp::dir().join("state"))
        .env("SHELL", &shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_HUP", &marker)
        .env("PTYRA_SHELL_PID", &shell_pid)
        .env("PTYRA_READY", &ready)
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve");
    let server_pid = server.id();
    let _keep = Reap(server);

    wait_until(|| Path::new(&socket).exists(), "server socket");
    wait_until(|| ready.exists(), "shell ready");
    let pid: u32 = fs::read_to_string(&shell_pid)
        .unwrap_or_default()
        .trim()
        .parse()
        .expect("shell pid");

    let first = view(&socket);
    assert!(first.contains("m15-shell"), "{first}");
    let pane = pane_id(&first);
    assert!(!marker.exists(), "closing the view sent SIGHUP");
    assert!(alive(pid), "closing the view dropped the shell");

    let second = view(&socket);
    assert_eq!(pane_id(&second), pane, "{second}");
    assert_eq!(
        history_line(&first),
        history_line(&second),
        "block history changed"
    );
    assert!(second.contains("m15-shell"), "{second}");
    assert!(second.contains("\"target\":\"live\""), "{second}");
    assert!(!marker.exists());
    assert!(alive(pid));

    signal(server_pid, "-TERM");
    wait_until(|| marker.exists(), "server stop did not send SIGHUP");
    assert!(!alive(pid), "stopped server left the shell running");

    let _ = fs::remove_file(&ready);
    let again = format!(
        "{}/ptyra-m15-again-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&again);
    let restarted = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("SHELL", "/bin/zsh")
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_STATE", temp::dir().join("again"))
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &again)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("restart");
    let _keep_again = Reap(restarted);
    wait_until(|| Path::new(&again).exists(), "restarted server");
    thread::sleep(Duration::from_millis(200));
    assert!(!ready.exists(), "the next start respawned the child");
    assert!(!alive(pid));

    let _ = fs::remove_file(&socket);
    let _ = fs::remove_file(&again);
    let _ = fs::remove_dir_all(&dir);
}

fn view(socket: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("attach")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", socket)
        .stdin(Stdio::null())
        .output()
        .expect("attach");
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    assert!(
        output.status.success(),
        "attach failed: {} {text}",
        String::from_utf8_lossy(&output.stderr)
    );
    text
}

fn history_line(text: &str) -> &str {
    text.lines().nth(1).unwrap_or("")
}

fn pane_id(text: &str) -> String {
    let key = "\"id\":\"";
    let start = text.find(key).expect("pane id") + key.len();
    let end = text[start..].find('"').expect("pane id end") + start;
    text[start..end].to_string()
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("{message}");
}

fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn signal(pid: u32, sig: &str) {
    let _ = Command::new("kill")
        .args([sig, &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m15-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

struct Reap(std::process::Child);

impl Drop for Reap {
    fn drop(&mut self) {
        signal(self.0.id(), "-TERM");
        let _ = self.0.wait();
    }
}

#[path = "support/temp.rs"]
mod temp;
