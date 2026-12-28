use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ptyra::frame::{decode_all, ServerFrame};

#[test]
fn the_grid_socket_welcomes_a_client_and_a_slow_writer_gets_a_snapshot() {
    let dir = scratch("grid");
    let socket = format!(
        "{}/ptyra-m17-{}.sock",
        temp::dir().display(),
        std::process::id()
    );
    let _ = fs::remove_file(&socket);
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        "#!/bin/sh\n\
         echo \"ready-$PTYRA_PANE_ID\"\n\
         n=0\n\
         while true; do\n\
           n=$((n+1))\n\
           echo \"ready-$PTYRA_PANE_ID tick-$PTYRA_PANE_ID-$n\"\n\
           sleep 0.02\n\
         done\n",
    )
    .expect("shell");
    let mut perms = fs::metadata(&shell).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&shell, perms).expect("chmod");

    let server = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("PTYRA_STATE", temp::dir().join("state"))
        .env("SHELL", &shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", &socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve");
    let _keep = Reap(server);
    wait_until(|| std::path::Path::new(&socket).exists(), "control socket");
    let pid = fs::read_to_string(format!("{socket}.pid")).expect("pid");
    let grid_path = format!("{}/ptyra-{}.grid.sock", temp::dir().display(), pid.trim());
    wait_until(|| std::path::Path::new(&grid_path).exists(), "grid socket");

    let listed = rpc(&socket, 1, "pane.list", "{}");
    let primary = first_id(&listed);
    wait_until(
        || {
            rpc(&socket, 2, "pane.read", &pane_params(&primary))
                .contains(&format!("ready-{primary}"))
        },
        "primary ready",
    );
    let created = rpc(&socket, 3, "pane.create", "{}");
    let extra = first_id(&created);
    assert_ne!(extra, primary, "{created}");
    wait_until(
        || rpc(&socket, 4, "pane.read", &pane_params(&extra)).contains(&format!("ready-{extra}")),
        "extra pane ready",
    );

    let mut client = UnixStream::connect(&grid_path).expect("grid connect");
    shrink_recv(&client);
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("timeout");
    writeln!(client, r#"{{"proto":1,"caps":[]}}"#).expect("hello");
    client.flush().expect("flush");
    let welcome = read_line(&mut client);
    assert!(welcome.contains("\"proto\":1"), "{welcome}");
    assert!(welcome.contains("\"connection_id\""), "{welcome}");
    assert!(!welcome.contains("workspace"), "{welcome}");

    let mut bad = UnixStream::connect(&grid_path).expect("bad connect");
    bad.set_read_timeout(Some(Duration::from_secs(2)))
        .expect("timeout");
    writeln!(bad, r#"{{"proto":2}}"#).expect("bad hello");
    bad.flush().expect("flush");
    let error = read_line(&mut bad);
    assert!(error.contains("ProtocolMismatch"), "{error}");
    let mut byte = [0u8; 1];
    let closed = bad.read(&mut byte).expect("mismatch close");
    assert_eq!(closed, 0, "a bad proto closes only that connection");

    let primary_screen = rpc(&socket, 5, "pane.read", &pane_params(&primary));
    let extra_screen = rpc(&socket, 6, "pane.read", &pane_params(&extra));
    assert!(
        primary_screen.contains(&format!("ready-{primary}")),
        "{primary_screen}"
    );
    assert!(
        extra_screen.contains(&format!("ready-{extra}")),
        "{extra_screen}"
    );

    let (ty, payload) = read_frame(&mut client).expect("first frame");
    assert_eq!(kind(ty, &payload), "snapshot");
    let mut seq = frame_seq(ty, &payload);
    writeln!(client, r#"{{"ack":{seq}}}"#).expect("ack");
    client.flush().expect("flush");

    // Both panes keep painting while this client catches up.
    let mut saw_diff = false;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        let Some((ty, payload)) = read_frame(&mut client) else {
            continue;
        };
        if kind(ty, &payload) == "diff" {
            saw_diff = true;
            let Some(ServerFrame::GridDiff(diff)) =
                decode_all(&ptyra::frame::wrap(ty, &payload).unwrap())
                    .unwrap()
                    .pop()
            else {
                unreachable!()
            };
            assert_eq!(diff.base_seq, seq);
            let seq = diff.seq;
            writeln!(client, r#"{{"ack":{seq}}}"#).expect("ack diff");
            client.flush().expect("flush");
            break;
        }
        if kind(ty, &payload) == "snapshot" {
            seq = frame_seq(ty, &payload);
            writeln!(client, r#"{{"ack":{seq}}}"#).expect("ack snap");
            client.flush().expect("flush");
        }
    }
    assert!(saw_diff, "a snapshot is followed by a diff");

    writeln!(client, r#"{{"raw_off":0,"max_bytes":5}}"#).expect("scroll");
    client.flush().expect("flush");
    let mut scrolled = None;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        let Some((ty, payload)) = read_frame(&mut client) else {
            continue;
        };
        if ty == 7 {
            scrolled = Some(payload);
            break;
        }
        if matches!(kind(ty, &payload).as_str(), "snapshot" | "diff") {
            let seq = frame_seq(ty, &payload);
            writeln!(client, r#"{{"ack":{seq}}}"#).expect("ack");
            client.flush().expect("flush");
        }
    }
    let scrolled = scrolled.expect("scrollback is pulled, not pushed");
    assert!(scrolled.len() >= 8, "{scrolled:?}");
    let raw_off = u64::from_le_bytes(scrolled[0..8].try_into().unwrap());
    assert_eq!(raw_off, 0);
    assert_eq!(&scrolled[8..], b"ready");

    client
        .set_read_timeout(Some(Duration::from_millis(200)))
        .expect("timeout");
    let drain_started = Instant::now();
    while drain_started.elapsed() < Duration::from_millis(500) {
        if read_frame(&mut client).is_none() {
            break;
        }
    }
    let before = latest_tick(
        &rpc(&socket, 7, "pane.read", &pane_params(&primary)),
        &primary,
    );
    let started = Instant::now();
    let mut moved = false;
    while started.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(100));
        let screen = rpc(&socket, 8, "pane.read", &pane_params(&primary));
        if latest_tick(&screen, &primary) > before {
            moved = true;
            break;
        }
    }
    assert!(moved, "a blocked grid writer stalled the pty reader");

    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("timeout");
    let mut kinds = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        let Some((ty, payload)) = read_frame(&mut client) else {
            continue;
        };
        if ty == 7 {
            continue;
        }
        let name = kind(ty, &payload);
        if name == "snapshot" || name == "diff" {
            kinds.push(name);
        }
        if kinds.last().is_some_and(|name| name == "snapshot") {
            break;
        }
        if kinds.len() > 4 {
            break;
        }
    }
    let snap_at = kinds.iter().position(|name| name == "snapshot");
    assert!(
        snap_at.is_some_and(|at| at <= 1),
        "the next frame after a blocked writer is a snapshot, saw {kinds:?}"
    );
}

fn kind(ty: u16, payload: &[u8]) -> String {
    let mut raw = Vec::new();
    let len = u32::try_from(payload.len() + 2).expect("len");
    raw.extend_from_slice(&len.to_le_bytes());
    raw.extend_from_slice(&ty.to_le_bytes());
    raw.extend_from_slice(payload);
    match decode_all(&raw).expect("decode").pop() {
        Some(ServerFrame::Snapshot(_)) => "snapshot".to_string(),
        Some(ServerFrame::GridDiff(_)) => "diff".to_string(),
        _ => format!("type-{ty}"),
    }
}

fn frame_seq(ty: u16, payload: &[u8]) -> u64 {
    let mut raw = Vec::new();
    let len = u32::try_from(payload.len() + 2).expect("len");
    raw.extend_from_slice(&len.to_le_bytes());
    raw.extend_from_slice(&ty.to_le_bytes());
    raw.extend_from_slice(payload);
    match decode_all(&raw).expect("decode").pop() {
        Some(ServerFrame::Snapshot(frame)) => frame.seq,
        Some(ServerFrame::GridDiff(frame)) => frame.seq,
        other => panic!("no seq in {other:?}"),
    }
}

fn read_frame(stream: &mut UnixStream) -> Option<(u16, Vec<u8>)> {
    let mut len_buf = [0u8; 4];
    if stream.read_exact(&mut len_buf).is_err() {
        return None;
    }
    let len = u32::from_le_bytes(len_buf) as usize;
    if !(2..=16 * 1024 * 1024).contains(&len) {
        return None;
    }
    let mut rest = vec![0u8; len];
    if stream.read_exact(&mut rest).is_err() {
        return None;
    }
    let ty = u16::from_le_bytes(rest[0..2].try_into().unwrap());
    Some((ty, rest[2..].to_vec()))
}

fn read_line(stream: &mut UnixStream) -> String {
    let mut out = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte).expect("line");
        if byte[0] == b'\n' {
            break;
        }
        out.push(byte[0]);
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn shrink_recv(stream: &UnixStream) {
    let size: libc::c_int = 1024;
    let rc = unsafe {
        libc::setsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVBUF,
            &size as *const libc::c_int as *const libc::c_void,
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    assert_eq!(rc, 0, "rcvbuf");
}

fn latest_tick(text: &str, pane: &str) -> u64 {
    let key = format!("tick-{pane}-");
    let mut best = 0;
    let mut rest = text;
    while let Some(at) = rest.find(&key) {
        let tail = &rest[at + key.len()..];
        let digits: String = tail.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<u64>() {
            best = best.max(n);
        }
        rest = &tail[digits.len()..];
    }
    best
}

fn pane_params(pane: &str) -> String {
    format!(r#"{{"target":"live","pane":"{pane}"}}"#)
}

fn rpc(socket: &str, id: u64, method: &str, params: &str) -> String {
    let mut stream = UnixStream::connect(socket).expect("connect");
    // Starting the server or a shell can be slow on a busy machine. A read must stay quick:
    // a stall is a bug.
    let starting = matches!(method, "pane.list" | "pane.create");
    let wait = if starting { 30 } else { 2 };
    stream
        .set_read_timeout(Some(Duration::from_secs(wait)))
        .expect("timeout");
    writeln!(
        stream,
        r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#
    )
    .expect("write");
    stream.flush().expect("flush");
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if stream.read_exact(&mut byte).is_err() {
            break;
        }
        if byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
    }
    String::from_utf8_lossy(&line).into_owned()
}

fn first_id(text: &str) -> String {
    let key = "\"id\":\"";
    let start = text.find(key).expect(text) + key.len();
    let end = text[start..].find('"').expect("id end") + start;
    text[start..end].to_string()
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    // macOS can delay first launch of the server and the generated shell.
    while start.elapsed() < Duration::from_secs(60) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(30));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m17-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

struct Reap(std::process::Child);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        thread::sleep(Duration::from_millis(40));
        let _ = Command::new("kill")
            .args(["-9", &self.0.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.0.wait();
    }
}

#[path = "support/temp.rs"]
mod temp;
