use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, CommandBuilder, PtySize};

fn drive(shell: &str, typed: &[u8], needle: &str) {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("pty");
    let mut cmd = CommandBuilder::new(env!("CARGO_BIN_EXE_ptyra"));
    cmd.env("PTYRA_STATE", temp::dir().join("state"));
    let socket = temp::dir().join("launch.sock");
    cmd.env("PTYRA_GRID_DIR", temp::dir());
    cmd.env("PTYRA_SOCKET", &socket);
    cmd.env("SHELL", shell);
    cmd.env("PTYRA_SKIP_USER_RC", "1");
    let mut child = pair.slave.spawn_command(cmd).expect("spawn");

    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let mut writer = pair.master.take_writer().expect("writer");
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    thread::sleep(Duration::from_millis(400));
    writer.write_all(typed).expect("type");
    writer.flush().expect("flush");

    let mut captured = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        while let Ok(bytes) = rx.try_recv() {
            captured.extend(bytes);
        }
        if String::from_utf8_lossy(&captured).contains(needle) {
            let _ = writer.write_all(b"exit\n");
            let _ = writer.flush();
            let exited = Instant::now();
            while exited.elapsed() < Duration::from_secs(2) {
                if child.try_wait().ok().flatten().is_some() {
                    stop_server(socket.to_str().unwrap());
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            stop_server(socket.to_str().unwrap());
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    stop_server(socket.to_str().unwrap());
    panic!("{}", String::from_utf8_lossy(&captured));
}

#[test]
fn the_binary_shows_what_was_typed_into_the_shell() {
    drive("/bin/sh", b"printf 'from-term\\n'\n", "from-term");
}

#[test]
fn the_status_line_shows_a_failed_command() {
    drive("/bin/zsh", b"false\n", "exit 1");
}

#[test]
fn a_control_socket_runs_a_command_in_the_shell() {
    let path = format!(
        "{}/ptyra-test-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = std::fs::remove_file(&path);
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("pty");
    let mut cmd = CommandBuilder::new(env!("CARGO_BIN_EXE_ptyra"));
    cmd.env("PTYRA_STATE", temp::dir().join("state"));
    cmd.env("SHELL", "/bin/zsh");
    cmd.env("PTYRA_SKIP_USER_RC", "1");
    cmd.env("PTYRA_GRID_DIR", temp::dir());
    cmd.env("PTYRA_SOCKET", &path);
    let mut child = pair.slave.spawn_command(cmd).expect("spawn");
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().expect("reader");
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut stream = None;
    for _ in 0..3000 {
        if let Ok(connected) = UnixStream::connect(&path) {
            stream = Some(connected);
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let mut stream = stream.expect("control socket");
    stream
        .set_read_timeout(Some(Duration::from_millis(500)))
        .expect("timeout");
    let request =
        r#"{"jsonrpc":"2.0","id":1,"method":"block.run","params":{"command":"echo from-socket"}}"#;
    let start = Instant::now();
    let mut response = String::new();
    while start.elapsed() < Duration::from_secs(60) {
        writeln!(stream, "{request}").expect("request");
        stream.flush().expect("flush");
        let mut line = String::new();
        let mut lines = BufReader::new(stream.try_clone().expect("clone"));
        if lines.read_line(&mut line).is_ok() && line.contains("command_typed") {
            response = line;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(
        response.contains("\"command_typed\":\"echo from-socket\""),
        "{response}"
    );

    let mut captured = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        while let Ok(bytes) = rx.try_recv() {
            captured.extend(bytes);
        }
        if String::from_utf8_lossy(&captured).contains("from-socket") {
            let _ = child.kill();
            stop_server(&path);
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    stop_server(&path);
    panic!("{}", String::from_utf8_lossy(&captured));
}

fn stop_server(path: &str) {
    let pid_path = format!("{path}.pid");
    if let Ok(text) = std::fs::read_to_string(&pid_path) {
        if let Ok(pid) = text.trim().parse::<u32>() {
            let _ = Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            thread::sleep(Duration::from_millis(50));
            let _ = Command::new("kill")
                .args(["-9", &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(pid_path);
}

#[path = "support/temp.rs"]
mod temp;
