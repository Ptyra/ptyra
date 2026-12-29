use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

#[path = "support/temp.rs"]
mod temp;

struct Home(PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        if let Ok(pid) = fs::read_to_string(self.0.join("ptyra.sock.pid")) {
            if let Ok(pid @ 2..) = pid.trim().parse::<i32>() {
                unsafe {
                    libc::kill(pid, libc::SIGTERM);
                }
            }
        }
    }
}

fn bridge() -> Child {
    Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("bridge")
        .env("HOME", temp::dir())
        .env("XDG_RUNTIME_DIR", temp::dir())
        .env("XDG_STATE_HOME", temp::dir())
        .env("SHELL", temp::dir().join("shell"))
        .env("PTYRA_ACCOUNT", "bridge-test")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn bridge_keeps_secret_local_and_reconnects_to_the_live_shell() {
    let shell = temp::dir().join("shell");
    fs::write(
        &shell,
        format!(
            "#!/bin/sh\necho $$ > '{0}/pid.tmp' && mv '{0}/pid.tmp' '{0}/pid'\nexec sleep 60\n",
            temp::dir().display()
        ),
    )
    .unwrap();
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o700)).unwrap();
    let home = Home(temp::dir().join(if cfg!(target_os = "macos") {
        "Library/Application Support/ptyra"
    } else {
        "ptyra"
    }));
    let mut previous = None;
    for _ in 0..2 {
        let mut control = bridge();
        let input = control.stdin.as_mut().unwrap();
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":"view.attach","params":{}})
        )
        .unwrap();
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":2,"method":"pane.list","params":{}})
        )
        .unwrap();
        let mut output = BufReader::new(control.stdout.take().unwrap());
        let mut reply = String::new();
        output.read_line(&mut reply).unwrap();
        let secret = fs::read_to_string(home.0.join("view.secret")).unwrap();
        assert!(!reply.contains(&secret));
        let view: Value = serde_json::from_str(&reply).unwrap();
        assert!(view["result"]["token"].is_string(), "{reply}");
        reply.clear();
        output.read_line(&mut reply).unwrap();
        let panes: Value = serde_json::from_str(&reply).unwrap();
        assert!(panes["result"][0]["id"].is_string(), "{reply}");
        let mut grid = bridge();
        writeln!(grid.stdin.as_mut().unwrap(),"{}",json!({"proto":1,"caps":[],"view":view["result"]["id"],"view_token":view["result"]["token"]})).unwrap();
        let mut frames = BufReader::new(grid.stdout.take().unwrap());
        reply.clear();
        frames.read_line(&mut reply).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&reply).unwrap()["proto"], 1);
        let mut size = [0; 4];
        frames.read_exact(&mut size).unwrap();
        let n = u32::from_le_bytes(size) as usize;
        assert!((1..=ptyra::frame::MAX_FRAME as usize).contains(&n));
        let mut raw = size.to_vec();
        raw.resize(n + 4, 0);
        frames.read_exact(&mut raw[4..]).unwrap();
        assert!(matches!(
            ptyra::frame::decode_all(&raw).unwrap().first(),
            Some(ptyra::frame::ServerFrame::Snapshot(_))
        ));
        assert!(grid.wait().unwrap().success());
        assert!(control.wait().unwrap().success());
        // An initial snapshot can arrive before the shell has executed its first line.
        let path = temp::dir().join("pid");
        let started = std::time::Instant::now();
        while !path.exists() && started.elapsed().as_secs() < 60 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let pid = fs::read_to_string(path).unwrap();
        assert_eq!(unsafe { libc::kill(pid.trim().parse().unwrap(), 0) }, 0);
        let current = (pid, panes["result"][0]["id"].clone(), secret);
        if let Some(old) = previous {
            assert_eq!(current, old);
        }
        previous = Some(current);
    }
}
