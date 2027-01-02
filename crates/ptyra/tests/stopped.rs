use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const STOP: &str = "{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"[Request interrupted by user]\"}]}}\n";
const OTHER: &str = "{\"type\":\"user\",\"message\":{\"content\":\"queued\"}}\n";

fn clean(program: &str) -> Command {
    let mut command = Command::new(program);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("PTYRA_") {
            command.env_remove(key);
        }
    }
    command
}

struct Turn {
    dir: PathBuf,
    claude: Child,
    helper: Option<i32>,
}

impl Turn {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ptyra-stopped-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("tty"), "").unwrap();
        let claude = clean("/bin/sh")
            .current_dir(&dir)
            .env("HOME", &dir)
            .env("PTYRA_REPORT", "token")
            .env("PTYRA_TTY", dir.join("tty"))
            .env("PTYRA_HOOK", env!("CARGO_BIN_EXE_ptyra"))
            .arg("-c")
            .arg("while IFS= read -r line; do eval \"$line\"; done")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self {
            dir,
            claude,
            helper: None,
        }
    }

    fn start(&mut self) {
        let config = clean(env!("CARGO_BIN_EXE_ptyra"))
            .args(["hooks", "claude"])
            .output()
            .unwrap();
        let config: serde_json::Value = serde_json::from_slice(&config.stdout).unwrap();
        let command = config["hooks"]["UserPromptSubmit"][0]["hooks"][1]["command"]
            .as_str()
            .expect("watch hook");
        let event = serde_json::json!({"transcript_path":self.dir.join("record")}).to_string();
        fs::write(self.dir.join("event"), event).unwrap();
        let script = format!(
            "/bin/sh -c '{}' < event > out 2> err; echo $? > status",
            command.replace('\'', "'\\''")
        );
        let start = Instant::now();
        writeln!(self.claude.stdin.as_mut().unwrap(), "{script}").unwrap();
        wait(|| self.dir.join("status").exists());
        assert_eq!(
            fs::read_to_string(self.dir.join("status")).unwrap().trim(),
            "0"
        );
        assert!(fs::read(self.dir.join("out")).unwrap().is_empty());
        assert!(fs::read(self.dir.join("err")).unwrap().is_empty());
        assert!(start.elapsed() < Duration::from_secs(1));
        wait(|| {
            self.helper = self.find_helper();
            self.helper.is_some()
        });
    }

    fn find_helper(&self) -> Option<i32> {
        let out = clean("/bin/ps")
            .args(["-axo", "pid=,stat=,command="])
            .output()
            .unwrap();
        assert!(out.status.success(), "ps failed: {out:?}");
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                let pid = fields.next()?.parse().ok()?;
                let state = fields.next()?;
                (line.contains("hook claude watching")
                    && line.contains(self.dir.to_str().unwrap())
                    && !state.starts_with('Z'))
                .then_some(pid)
            })
    }

    fn append(&self, text: &str) {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("record"))
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }
    fn text(&self) -> String {
        fs::read_to_string(self.dir.join("tty")).unwrap()
    }
    fn idle(&self) {
        wait(|| self.text() == "\x1b]7701;token;claude;idle\x07");
        wait(|| self.find_helper().is_none());
    }
    fn quiet(&self) {
        thread::sleep(Duration::from_secs(1));
        assert_eq!(self.text(), "");
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        let _ = self.claude.kill();
        let _ = self.claude.wait();
        if let Some(pid) = self.helper {
            unsafe {
                libc::kill(pid, libc::SIGKILL);
            }
        }
        if !std::thread::panicking() {
            wait(|| self.find_helper().is_none());
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn wait(mut check: impl FnMut() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(start.elapsed() < Duration::from_secs(30), "timed out");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_stop_reports_idle() {
    let mut t = Turn::new("stop");
    t.start();
    t.append(STOP);
    t.idle();
}
#[test]
fn a_queued_message_reports_nothing() {
    let mut t = Turn::new("queued");
    t.start();
    t.append(&format!("{STOP}{OTHER}"));
    t.quiet();
}
#[test]
fn a_finished_turn_ends_the_helper() {
    let mut t = Turn::new("ended");
    t.start();
    t.append("{\"type\":\"system\",\"subtype\":\"turn_duration\"}\n");
    wait(|| t.find_helper().is_none());
    assert_eq!(t.text(), "");
}
#[test]
fn the_helper_ends_with_claude() {
    let mut t = Turn::new("exit");
    t.start();
    t.claude.kill().unwrap();
    t.claude.wait().unwrap();
    wait(|| t.find_helper().is_none());
    assert_eq!(t.text(), "");
}
#[test]
fn old_stops_do_not_count() {
    let mut t = Turn::new("old");
    t.append(STOP);
    t.start();
    t.quiet();
}
#[test]
fn a_partial_line_waits_for_newline() {
    let mut t = Turn::new("partial");
    t.start();
    t.append(STOP.trim_end());
    t.quiet();
    t.append("\n");
    t.idle();
}
#[test]
fn a_missing_record_is_read_from_the_start() {
    let mut t = Turn::new("missing");
    t.start();
    t.append(STOP);
    t.idle();
}
#[test]
fn a_large_record_is_skipped() {
    let mut t = Turn::new("large");
    let f = fs::File::create(t.dir.join("record")).unwrap();
    f.set_len(101 * 1024 * 1024).unwrap();
    t.start();
    t.append(STOP);
    t.idle();
}
#[test]
fn a_shorter_replacement_is_read_from_the_start() {
    let mut t = Turn::new("replace");
    t.append(&"x".repeat(4096));
    t.start();
    fs::write(t.dir.join("new"), STOP).unwrap();
    fs::rename(t.dir.join("new"), t.dir.join("record")).unwrap();
    t.idle();
}
#[test]
fn a_gone_terminal_is_silent() {
    let mut t = Turn::new("tty");
    t.start();
    fs::remove_file(t.dir.join("tty")).unwrap();
    t.append(STOP);
    wait(|| t.find_helper().is_none());
    assert!(!t.dir.join("tty").exists());
}
#[test]
fn invalid_hooks_are_silent() {
    let t = Turn::new("invalid");
    for (pid, token, input) in [
        ("1", "token", "{}"),
        ("bad", "token", "{}"),
        ("123", "", "{}"),
        ("123", "token", "bad json"),
        ("123", "token", r#"{"transcript_path":"relative"}"#),
    ] {
        let start = Instant::now();
        let mut child = clean(env!("CARGO_BIN_EXE_ptyra"))
            .args(["hook", "claude", "watch", pid])
            .env("HOME", &t.dir)
            .current_dir(&t.dir)
            .env("PTYRA_REPORT", token)
            .env("PTYRA_TTY", t.dir.join("tty"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let out = child.wait_with_output().unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(out.status.success());
        assert!(out.stdout.is_empty() && out.stderr.is_empty());
    }
}

#[test]
fn a_partial_queued_message_delays_the_report() {
    let mut t = Turn::new("partial-queued");
    t.start();
    t.append(&format!("{STOP}{}", OTHER.trim_end()));
    t.quiet();
    t.append("\n");
    t.quiet();
}

#[test]
fn an_assistant_entry_clears_the_stop() {
    let mut t = Turn::new("assistant");
    t.start();
    t.append(&format!("{STOP}{{\"type\":\"assistant\"}}\n"));
    t.quiet();
}
