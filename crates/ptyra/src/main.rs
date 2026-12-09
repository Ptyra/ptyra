//! `ptyra` runs a shell on a pty and draws it on this terminal.
//! `ptyra dump <command>` runs one command and prints the screen.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

static STOP: AtomicBool = AtomicBool::new(false);
/// The write end of a pipe whose reader wakes the main loop (M36). A signal handler
/// may only call async-signal-safe functions, and `write` is one.
static STOP_PIPE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
    let fd = STOP_PIPE.load(Ordering::Relaxed);
    if fd >= 0 {
        unsafe { libc::write(fd, [1u8].as_ptr().cast(), 1) };
    }
}

use portable_pty::CommandBuilder;
use ptyra::frame::{self, GridDiff, RowSpan, ServerFrame, Snapshot};
use ptyra::integrate::ShellHooks;
use ptyra::{bind_user_socket, Bus, Fault, Flushed, Grid, Live, PendingWait, PtyPane, Wait, Wake};

mod durable;
mod tasks;
mod telemetry;
mod window;

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("dump") => dump(args.collect()),
        Some("serve") => serve(),
        Some("attach") => attach(),
        Some("window") => window::open(),
        Some(_) => {
            eprintln!("usage: ptyra [serve|attach|window|dump <command>]");
            ExitCode::from(2)
        }
        None => {
            if unsafe { libc::isatty(0) } != 1 {
                eprintln!("ptyra: stdin is not a terminal");
                eprintln!("run `ptyra serve` or `ptyra dump <command>`");
                return ExitCode::from(2);
            }
            let socket = control_path();
            let (rows, cols) = window_size();
            ensure_server(&socket, rows, cols);
            eprintln!("control {}", socket.display());
            attach()
        }
    }
}

fn dump(args: Vec<String>) -> ExitCode {
    let command = args.join(" ");
    if command.is_empty() {
        eprintln!("usage: ptyra dump <command>");
        return ExitCode::from(2);
    }
    let mut pane = PtyPane::spawn(24, 80, &command);
    let status = pane.wait_timeout(Duration::from_secs(2));
    println!("{}", pane.screen_text());
    if status.is_some_and(|status| status.success()) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn serve() -> ExitCode {
    ptyra::interactive();
    let wake = Arc::new(Wake::default());
    let mut fds = [-1; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } == 0 {
        STOP_PIPE.store(fds[1], Ordering::Relaxed);
        let wake = Arc::clone(&wake);
        thread::spawn(move || {
            let mut byte = [0u8; 1];
            while unsafe { libc::read(fds[0], byte.as_mut_ptr().cast(), 1) } > 0 {
                wake.wake();
            }
        });
    }
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_stop as *const () as libc::sighandler_t;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut());
        libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut());
    }
    let socket_path = control_path();
    let state = durable::dir();
    let _ = fs::create_dir_all(&state);
    let account = stored_account(&state);
    // The pid file exists before the socket does, so a client that sees the socket can read it.
    let _pid = PidFile::create(&socket_path);
    let mut control = serve_control(&socket_path);
    if control.listener.is_none() {
        eprintln!("ptyra: could not listen on {}", socket_path.display());
        return ExitCode::from(1);
    }
    let grid_path = PathBuf::from(format!("/tmp/ptyra-{}.grid.sock", std::process::id()));
    let mut grid_sock = serve_control(&grid_path);
    eprintln!("control {}", socket_path.display());
    let (rows, cols) = server_size();
    let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let hooks = ShellHooks::install();
    let (grid_rows, _) = Live::layout(rows);
    let socket = socket_path.to_str().unwrap_or("").to_string();
    let layout_path = state.join("layout.json");
    let mut bus = Bus::resume(&shell, &socket, env::current_dir().ok(), &layout_path);
    let mut store = durable::Store::open(&state, bus.workspace());
    let mut telem = telemetry::Telemetry::open(&state, account.is_some());
    let mut board = tasks::Board::open(&state);
    let mut panes: HashMap<String, PtyPane> = HashMap::new();
    let primary = bus.primary().to_string();
    if let Some(name) = &account {
        bus.set_account(name);
    }
    let (ctrl_tx, ctrl_rx) = mpsc::channel::<(String, Sender<String>)>();
    let listener = control.take_listener();
    let control_account = account.clone();
    let control_wake = Arc::clone(&wake);
    thread::spawn(move || {
        if let Some(listener) = listener {
            accept_control(listener, ctrl_tx, control_account, control_wake);
        }
    });
    let mut grid = Grid::open(&primary);
    if let Some(name) = &account {
        grid.set_account(name);
    }
    let hub = Arc::new(GridHub {
        grid: Mutex::new(grid),
        outs: Mutex::new(HashMap::new()),
        resize: Mutex::new(None),
        wake: Arc::clone(&wake),
    });
    if let Some(listener) = grid_sock.take_listener() {
        let hub = Arc::clone(&hub);
        thread::spawn(move || accept_grid(listener, hub));
    }
    let _grid = grid_sock;
    let opened = Instant::now();
    let mut seq = 0u64;
    // The primary changed since the last grid frame.
    let mut dirty = false;
    let mut held: Vec<Held> = Vec::new();
    // Panes with output or an exit this pass, and whether a call ran (M36).
    let mut touched: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut called = true;
    // Panes whose screen changed since it was last read, and when each was read.
    let mut stale: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut last_read: HashMap<String, Instant> = HashMap::new();
    // `view.frame` calls whose caller has the current frame (M36).
    let mut frames: Vec<HeldFrame> = Vec::new();
    let mut frames_dirty = false;
    let mut frames_checked = Instant::now();
    loop {
        if STOP.load(Ordering::Relaxed) {
            bus.save_layout(&layout_path);
            for pane in panes.values() {
                pane.hangup();
            }
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(2) {
                let mut pending = false;
                for pane in panes.values_mut() {
                    if pane.wait_timeout(Duration::from_millis(20)).is_none() {
                        pending = true;
                    }
                }
                if !pending {
                    break;
                }
            }
            break;
        }
        // The calls this pass answers. They see every pane's screen as it is now.
        let lines: Vec<(String, Sender<String>)> = ctrl_rx.try_iter().collect();
        bring_up(&mut bus, &mut panes, &hooks, &shell, grid_rows, cols, &wake);
        if let Some((rows, cols)) = hub.resize.lock().expect("resize").take() {
            if let Some(pane) = panes.get_mut(&primary) {
                pane.resize(rows, cols);
            }
        }
        bus.save_layout(&layout_path);
        let open = bus.open_ids();
        let gone: Vec<String> = panes
            .keys()
            .filter(|id| !open.contains(*id))
            .cloned()
            .collect();
        for id in gone {
            panes.remove(&id);
            bus.note_images(&id, Vec::new());
        }
        let ids: Vec<String> = panes.keys().cloned().collect();
        let mut alt = false;
        let mut mouse = false;
        let mut primary_text = String::new();
        let mut primary_output = Vec::new();
        let at = store.out_len();
        for id in &ids {
            if let Some(pane) = panes.get(id) {
                bus.note_secret(id, pane.secret_input());
            }
            let Some((output, pane_alt, pane_mouse)) = panes.get_mut(id).map(|pane| {
                (
                    pane.take_output(),
                    pane.alternate_screen(),
                    pane.mouse_tracking(),
                )
            }) else {
                continue;
            };
            // A pane with no new output has the same screen: it is not re-read. A pane
            // in a flood is re-read at most every 16 ms, like a frame, so the loop does
            // not hold the screen lock the reader needs (M36).
            if !output.is_empty() {
                touched.insert(id.clone());
                stale.insert(id.clone());
            }
            let due = stale.contains(id)
                && (!lines.is_empty()
                    || last_read
                        .get(id)
                        .is_none_or(|at: &Instant| at.elapsed() >= Duration::from_millis(16)));
            let text = if due {
                stale.remove(id);
                frames_dirty = true;
                last_read.insert(id.clone(), Instant::now());
                panes.get(id).map(PtyPane::screen_text)
            } else {
                None
            };
            store.append_out(&output);
            let appearance = bus.owner_appearance();
            if let Some(pane) = panes.get_mut(id) {
                store.terminal_in(id, &pane.write_replies());
                store.terminal_in(id, &pane.set_appearance(appearance));
                if text.is_some() {
                    bus.note_vt(id, pane.vt_state());
                }
            }
            if id == &primary {
                alt = pane_alt;
                mouse = pane_mouse;
                if let Some(text) = &text {
                    primary_text = text.clone();
                }
                primary_output = output.clone();
            }
            bus.feed(id, &output);
            bus.note_flags(id, pane_alt, pane_mouse);
            if text.is_some() {
                if let Some(pane) = panes.get(id) {
                    let images = pane.images();
                    if id == &primary {
                        publish_images(&hub, id, &images);
                    }
                    bus.note_images(id, images);
                }
            }
            // The primary's exit stops the server below. Any other pane's exit aborts its block.
            if id != &primary && panes.get_mut(id).is_some_and(PtyPane::try_exited) {
                bus.process_exited(id);
                touched.insert(id.clone());
            }
            if let Some(text) = &text {
                bus.note_screen(id, text);
                bus.note_primary(id, text, pane_alt);
            }
        }
        if !primary_output.is_empty() {
            hub.grid.lock().expect("grid").write_output(&primary_output);
        }
        dirty |= !primary_output.is_empty();
        // Mode 2026 holds grid frames until the reset, or for at most 150 ms (M33).
        let hold = panes.get(&primary).is_some_and(PtyPane::held);
        if dirty && !hold {
            dirty = false;
            seq = seq.saturating_add(1);
            let painted = last_line(&primary_text);
            let client_ids = hub.grid.lock().expect("grid").ids();
            for id in client_ids {
                hub.grid.lock().expect("grid").paint(&id, seq, 0, &painted);
            }
        }
        let now = u64::try_from(opened.elapsed().as_millis()).unwrap_or(u64::MAX);
        if let Some(pane) = panes.get(&primary) {
            pane.with_screen(|screen| publish_grid(&hub, screen, &primary, now, seq));
        }
        // Blocks change on output, on an exit, or on a call. Only those panes are synced.
        for id in bus.open_ids() {
            if called || touched.contains(&id) {
                let rows = bus.blocks(&id);
                store.sync(&id, &rows, at);
            }
        }
        // Held frames are checked when something changed, at most every 16 ms, and
        // answered as they are at their deadline.
        frames_dirty |= called || !touched.is_empty();
        let now_frames = Instant::now();
        if !frames.is_empty()
            && ((frames_dirty && now_frames.duration_since(frames_checked) >= FRAME_PACE)
                || frames.iter().any(|held| now_frames >= held.deadline))
        {
            frames_dirty = false;
            frames_checked = now_frames;
            frames.retain(|held| {
                let (response, _) = bus.call(&held.line, alt, mouse);
                if now_frames >= held.deadline
                    || frame_version(&response).as_deref() != Some(held.after.as_str())
                {
                    let _ = held.reply.send(response);
                    return false;
                }
                true
            });
        }
        touched.clear();
        called = false;
        settle(&mut held, &bus, alt, mouse);
        for (line, reply) in lines {
            // A call can change any pane. The next pass runs at once and syncs them all.
            called = true;
            // A frame the caller already has is held until it changes (M36).
            if let Some(after) = frame_after(&line) {
                let (response, _) = bus.call(&line, alt, mouse);
                if frame_version(&response).as_deref() == Some(after.as_str()) {
                    frames.push(HeldFrame {
                        line,
                        after,
                        reply,
                        deadline: Instant::now() + FRAME_HOLD,
                    });
                } else {
                    let _ = reply.send(response);
                }
                continue;
            }
            // A model call can take seconds. It runs beside the loop so panes keep painting.
            if let Some(job) = Bus::model_job(&line) {
                thread::spawn(move || {
                    let _ = reply.send(job());
                });
                continue;
            }
            if let Some(response) = telem.opt_line(&line) {
                let _ = reply.send(response);
                continue;
            }
            if let Some(response) = board.handle(&line) {
                let _ = reply.send(response);
                continue;
            }
            if let Some(response) = store.replay(&line) {
                let _ = reply.send(response);
                continue;
            }
            match bus.start_wait(&line, alt, mouse) {
                Some(Ok(Wait::Ready(response))) => {
                    store.remember(&line, &response);
                    telem.note(&line, &response);
                    let write = bus.take_staged();
                    send_input(&mut store, &mut panes, &bus, &write);
                    let _ = reply.send(response);
                }
                Some(Ok(Wait::Pending(wait))) => {
                    let write = bus.take_staged();
                    send_input(&mut store, &mut panes, &bus, &write);
                    let deadline = Instant::now() + Duration::from_millis(wait.timeout_ms());
                    held.push(Held {
                        wait,
                        reply,
                        deadline,
                    });
                }
                Some(Err(response)) => {
                    store.remember(&line, &response);
                    let write = bus.take_staged();
                    send_input(&mut store, &mut panes, &bus, &write);
                    let _ = reply.send(response);
                }
                None => {
                    let (response, write) = bus.call(&line, alt, mouse);
                    store.remember(&line, &response);
                    telem.note(&line, &response);
                    send_input(&mut store, &mut panes, &bus, &write);
                    let _ = reply.send(response);
                }
            }
        }
        let primary_done = panes
            .get_mut(&primary)
            .and_then(|pane| pane.wait_timeout(Duration::ZERO))
            .is_some();
        if primary_done {
            break;
        }
        // Sleep until a wake, or the earliest thing that is due on a clock (M36).
        let frames_due = {
            let outs = hub.outs.lock().expect("outs");
            let grid = hub.grid.lock().expect("grid");
            outs.keys().any(|id| grid.waiting(id))
        };
        let timeout = if called {
            Some(Duration::ZERO)
        } else if !held.is_empty() {
            // ponytail: held waits poll at 100 Hz; compute each wait's own deadline if many are held.
            Some(Duration::from_millis(10))
        } else if frames_due || dirty || !stale.is_empty() || (frames_dirty && !frames.is_empty()) {
            Some(Duration::from_millis(16))
        } else {
            frames
                .iter()
                .map(|held| held.deadline.saturating_duration_since(Instant::now()))
                .min()
        };
        wake.wait(timeout);
    }
    ExitCode::SUCCESS
}

/// How long a `view.frame` with `after` is held at most, and how often held frames
/// are rebuilt while something changes (M36).
const FRAME_HOLD: Duration = Duration::from_secs(1);
const FRAME_PACE: Duration = Duration::from_millis(16);

struct HeldFrame {
    line: String,
    after: String,
    reply: Sender<String>,
    deadline: Instant,
}

/// The `after` of a `view.frame` call, if it has one.
fn frame_after(line: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    if value.get("method")?.as_str()? != "view.frame" {
        return None;
    }
    value["params"]["after"].as_str().map(str::to_string)
}

fn frame_version(response: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(response).ok()?;
    value["result"]["version"].as_str().map(str::to_string)
}

struct Out {
    tx: SyncSender<Vec<u8>>,
    last_sent: AtomicU64,
    /// The newest image seq queued to this client. A client that connects later gets
    /// the table as it is.
    images_sent: AtomicU64,
}

struct GridHub {
    grid: Mutex<Grid>,
    outs: Mutex<HashMap<String, Out>>,
    /// The size owner's last resize, for the main loop to apply (M34).
    resize: Mutex<Option<(u16, u16)>>,
    /// Wakes the main loop on a hello, an ack, a resize, or a disconnect (M36).
    wake: Arc<Wake>,
}

fn accept_grid(listener: UnixListener, hub: Arc<GridHub>) {
    for conn in listener.incoming().flatten() {
        let hub = Arc::clone(&hub);
        thread::spawn(move || {
            ptyra::interactive();
            grid_client(conn, hub)
        });
    }
}

fn grid_client(mut conn: UnixStream, hub: Arc<GridHub>) {
    shrink_send(&conn);
    let Some(request) = read_client_line(&mut conn) else {
        return;
    };
    let welcome = hub
        .grid
        .lock()
        .expect("grid")
        .hello(&request, peer_uid(&conn));
    let welcome = match welcome {
        Ok(welcome) => welcome,
        Err(Fault::ProtocolMismatch) => {
            let _ = writeln!(conn, "{{\"error\":\"ProtocolMismatch\"}}");
            return;
        }
        Err(_) => {
            let _ = writeln!(conn, "{{\"error\":\"Rejected\"}}");
            return;
        }
    };
    let line = serde_json::to_string(&welcome).unwrap_or_default();
    if writeln!(conn, "{line}").is_err() {
        return;
    }
    let id = welcome.connection_id;
    hub.grid.lock().expect("grid").reconnect(&id);
    let (tx, rx) = mpsc::sync_channel(8);
    hub.outs.lock().expect("outs").insert(
        id.clone(),
        Out {
            tx,
            last_sent: AtomicU64::new(0),
            images_sent: AtomicU64::new(0),
        },
    );
    let mut writer = match conn.try_clone() {
        Ok(writer) => writer,
        Err(_) => return,
    };
    thread::spawn(move || {
        while let Ok(frame) = rx.recv() {
            if writer
                .write_all(&frame)
                .and_then(|_| writer.flush())
                .is_err()
            {
                break;
            }
        }
    });
    hub.wake.wake();
    while let Some(line) = read_client_line(&mut conn) {
        on_client_line(&hub, &id, &line);
        hub.wake.wake();
    }
    hub.outs.lock().expect("outs").remove(&id);
    hub.wake.wake();
}

fn on_client_line(hub: &GridHub, id: &str, line: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
        return;
    };
    if let Some(seq) = value.get("ack").and_then(|seq| seq.as_u64()) {
        hub.grid.lock().expect("grid").ack(id, seq);
    }
    if let Some(size) = value.get("resize") {
        // The size owner is the earliest grid client still attached. Others change nothing.
        let owner = {
            let outs = hub.outs.lock().expect("outs");
            hub.grid
                .lock()
                .expect("grid")
                .ids()
                .into_iter()
                .find(|client| outs.contains_key(client))
        };
        let dim = |key: &str| {
            size.get(key)
                .and_then(|n| n.as_u64())
                .and_then(|n| u16::try_from(n).ok())
        };
        if owner.as_deref() == Some(id) {
            if let (Some(rows), Some(cols)) = (dim("rows"), dim("cols")) {
                *hub.resize.lock().expect("resize") = Some((rows, cols));
            }
        }
        return;
    }
    let Some(raw_off) = value.get("raw_off").and_then(|off| off.as_u64()) else {
        return;
    };
    let max_bytes = value
        .get("max_bytes")
        .and_then(|max| max.as_u64())
        .unwrap_or(0);
    let bytes = hub
        .grid
        .lock()
        .expect("grid")
        .scrollback(raw_off, max_bytes);
    let frame = scroll_frame(raw_off, &bytes);
    let tx = hub
        .outs
        .lock()
        .expect("outs")
        .get(id)
        .map(|out| out.tx.clone());
    if let Some(tx) = tx {
        let _ = tx.send(frame);
    }
}

/// One type 3 frame per new image, only to grid clients that accepted `images`.
fn publish_images(hub: &GridHub, pane: &str, images: &[ptyra::kitty::Image]) {
    let Some(newest) = images.iter().map(|image| image.seq).max() else {
        return;
    };
    let ids = hub.grid.lock().expect("grid").ids();
    for id in ids {
        if !hub.grid.lock().expect("grid").accepts_image(&id) {
            continue;
        }
        let outs = hub.outs.lock().expect("outs");
        let Some(out) = outs.get(&id) else {
            continue;
        };
        let sent = out.images_sent.load(Ordering::Relaxed);
        if newest <= sent {
            continue;
        }
        for image in images.iter().filter(|image| image.seq > sent) {
            let framed = frame::encode(&ServerFrame::Image(frame::ImageFrame {
                pane: pane.to_string(),
                seq: image.seq,
                bytes: image.bytes.to_vec(),
                id: image.id,
                row: image.row,
                col: image.col,
                format: image.format,
                width: image.width,
                height: image.height,
            }));
            let Ok(framed) = framed else {
                continue;
            };
            // A full queue keeps the seq, so the next loop tries this image again.
            if out.tx.try_send(framed).is_err() {
                break;
            }
            out.images_sent.store(image.seq, Ordering::Relaxed);
        }
    }
}

/// Runs under the primary's screen lock: an open mode 2026 update flushes nothing,
/// and the snapshot is built once, only if some client has a frame to flush.
fn publish_grid(hub: &GridHub, screen: &ptyra::Screen, pane: &str, now: u64, seq: u64) {
    if screen.held() {
        return;
    }
    let mut built: Option<Snapshot> = None;
    let ids = hub.grid.lock().expect("grid").ids();
    for id in ids {
        let last_sent = {
            let outs = hub.outs.lock().expect("outs");
            let Some(out) = outs.get(&id) else {
                continue;
            };
            out.last_sent.load(Ordering::Relaxed)
        };
        if seq.saturating_sub(last_sent) > 30 {
            hub.grid.lock().expect("grid").reconnect(&id);
        }
        let flushed = hub.grid.lock().expect("grid").flush(&id, now);
        let Some(flushed) = flushed else {
            continue;
        };
        let screen = built.get_or_insert_with(|| screen.snapshot(pane, seq));
        let Ok(bytes) = encode_flushed(screen, &flushed) else {
            continue;
        };
        let queued = {
            let outs = hub.outs.lock().expect("outs");
            if let Some(out) = outs.get(&id) {
                match out.tx.try_send(bytes) {
                    Ok(()) => {
                        out.last_sent.store(flushed.seq, Ordering::Relaxed);
                        true
                    }
                    Err(_) => false,
                }
            } else {
                false
            }
        };
        if !queued {
            hub.grid.lock().expect("grid").reconnect(&id);
        }
    }
}

/// The primary pane's cells at the flushed seq (M33).
// ponytail: a diff carries every row; send only changed rows when bandwidth matters.
fn encode_flushed(screen: &Snapshot, flushed: &Flushed) -> Result<Vec<u8>, frame::FrameError> {
    if flushed.kind == "snapshot" {
        frame::encode(&ServerFrame::Snapshot(Snapshot {
            seq: flushed.seq,
            ..screen.clone()
        }))
    } else {
        frame::encode(&ServerFrame::GridDiff(GridDiff {
            pane: screen.pane.clone(),
            seq: flushed.seq,
            base_seq: flushed.seq.saturating_sub(1),
            buffer: screen.buffer.clone(),
            rows: screen
                .rows
                .iter()
                .enumerate()
                .map(|(y, cells)| RowSpan {
                    y: u16::try_from(y).unwrap_or(u16::MAX),
                    cells: cells.clone(),
                })
                .collect(),
        }))
    }
}

fn scroll_frame(raw_off: u64, bytes: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(8 + bytes.len());
    payload.extend_from_slice(&raw_off.to_le_bytes());
    payload.extend_from_slice(bytes);
    frame::wrap(frame::SCROLLBACK, &payload).unwrap_or_default()
}

fn last_line(text: &str) -> String {
    text.lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .chars()
        .take(200)
        .collect()
}

fn read_client_line(conn: &mut UnixStream) -> Option<String> {
    let mut out = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if conn.read_exact(&mut byte).is_err() {
            return None;
        }
        if byte[0] == b'\n' {
            break;
        }
        out.push(byte[0]);
        if out.len() > 8192 {
            return None;
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

fn peer_uid(stream: &UnixStream) -> Option<u32> {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    let rc = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    if rc == 0 {
        Some(uid)
    } else {
        None
    }
}

fn shrink_send(stream: &UnixStream) {
    let size: libc::c_int = 1024;
    unsafe {
        libc::setsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_SNDBUF,
            &size as *const libc::c_int as *const libc::c_void,
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        );
    }
}

fn bring_up(
    bus: &mut Bus,
    panes: &mut HashMap<String, PtyPane>,
    hooks: &ShellHooks,
    fallback: &str,
    rows: u16,
    cols: u16,
    wake: &Arc<Wake>,
) {
    for id in bus.open_ids() {
        if panes.contains_key(&id) {
            continue;
        }
        let Some(record) = bus.record(&id) else {
            continue;
        };
        if record.aborted {
            continue;
        }
        let shell = record
            .shell
            .clone()
            .filter(|shell| !shell.is_empty())
            .unwrap_or_else(|| fallback.to_string());
        let cwd = record.cwd.clone();
        let env = bus.spawn_env_for(&id);
        let started = match &record.ssh {
            Some(args) => start_ssh(args, env, cwd.as_deref(), rows, cols, wake),
            None => start_shell(hooks, &shell, env, cwd.as_deref(), rows, cols, wake),
        };
        match started {
            Ok(pane) => {
                bus.note_emulator(&id, pane.screen_handle());
                panes.insert(id, pane);
            }
            Err(()) => bus.mark_aborted(&id),
        }
    }
}

/// `ssh -t <args> <bootstrap>`: the remote shell gets the same hooks as a local one (M29).
fn start_ssh(
    args: &[String],
    env: HashMap<String, String>,
    cwd: Option<&str>,
    rows: u16,
    cols: u16,
    wake: &Arc<Wake>,
) -> Result<PtyPane, ()> {
    let mut command = CommandBuilder::new("ssh");
    command.arg("-t");
    command.args(args);
    let skip = env::var("PTYRA_SKIP_USER_RC").is_ok_and(|value| !value.is_empty());
    let nonce = env.get("PTYRA_NONCE").cloned().unwrap_or_default();
    command.arg(ptyra::integrate::remote_command(skip, &nonce));
    command.env("TERM", "xterm-256color");
    if let Some(dir) = cwd.filter(|dir| !dir.is_empty()) {
        command.cwd(dir);
    }
    for (key, value) in env {
        command.env(key, value);
    }
    PtyPane::start_woken(rows, cols.max(1), command, Some(Arc::clone(wake)))
}

fn start_shell(
    hooks: &ShellHooks,
    shell: &str,
    env: HashMap<String, String>,
    cwd: Option<&str>,
    rows: u16,
    cols: u16,
    wake: &Arc<Wake>,
) -> Result<PtyPane, ()> {
    let mut command = hooks.command(shell);
    if let Some(dir) = cwd {
        if !dir.is_empty() {
            command.cwd(dir);
        }
    }
    for (key, value) in env {
        command.env(key, value);
    }
    PtyPane::start_woken(rows, cols.max(1), command, Some(Arc::clone(wake)))
}

/// Writes input to the target pane and logs it to `pty_in`, unless the pane has echo off.
/// Then the bytes still reach the program, and the log gets only a redaction record.
fn send_input(
    store: &mut durable::Store,
    panes: &mut HashMap<String, PtyPane>,
    bus: &Bus,
    bytes: &[u8],
) {
    if bytes.is_empty() {
        return;
    }
    let target = bus.write_target();
    let Some(pane) = panes.get_mut(&target) else {
        store.append_in(bytes);
        return;
    };
    if pane.secret_input() {
        store.redact_in(&target);
    } else {
        store.append_in(bytes);
    }
    pane.write_all(bytes);
}

fn attach() -> ExitCode {
    let socket = control_path();
    if unsafe { libc::isatty(0) } != 1 {
        return snapshot(&socket);
    }
    tty_view(&socket)
}

fn snapshot(socket: &Path) -> ExitCode {
    let mut rpc = match Rpc::connect(socket) {
        Ok(rpc) => rpc,
        Err(err) => {
            eprintln!("ptyra: no server at {}: {err}", socket.display());
            return ExitCode::from(2);
        }
    };
    let chosen = env::var("PTYRA_PANE").unwrap_or_default();
    let read = if chosen.is_empty() {
        "{\"target\":\"live\"}".to_string()
    } else {
        format!("{{\"target\":\"live\",\"pane\":\"{chosen}\"}}")
    };
    for (method, params) in [
        ("pane.list", "{}".to_string()),
        ("block.list", "{}".to_string()),
        ("pane.read", read),
    ] {
        match rpc.call(method, &params) {
            Ok(line) => println!("{line}"),
            Err(err) => {
                eprintln!("ptyra: {err}");
                return ExitCode::from(1);
            }
        }
    }
    ExitCode::SUCCESS
}

fn tty_view(socket: &Path) -> ExitCode {
    let mut rpc = match Rpc::connect(socket) {
        Ok(rpc) => rpc,
        Err(err) => {
            eprintln!("ptyra: no server at {}: {err}", socket.display());
            return ExitCode::from(2);
        }
    };
    let kitty = kitty_host();
    let caps = if kitty {
        r#"{"caps":["images","kitty"]}"#
    } else {
        "{}"
    };
    let attached = rpc.call("view.attach", caps).unwrap_or_default();
    let client = json_field(&attached, "id");
    let mut placed = String::new();
    let raw = RawTerm::enter();
    let (rows, _cols) = window_size();
    // Keys and frames arrive on one channel, so the view waits on both and polls
    // neither (M36). A frame call holds until the frame differs from the last one.
    enum Input {
        Keys(Vec<u8>),
        Frame(Option<String>),
    }
    let (tx, rx) = mpsc::channel::<Input>();
    let keys_tx = tx.clone();
    thread::spawn(move || {
        let mut stdin = io::stdin();
        let mut buf = [0u8; 1024];
        loop {
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if keys_tx.send(Input::Keys(buf[..n].to_vec())).is_err() {
                        break;
                    }
                }
            }
        }
    });
    let frame_socket = socket.to_path_buf();
    let frame_client = client.clone();
    thread::spawn(move || {
        let Ok(mut frames) = Rpc::connect(&frame_socket) else {
            let _ = tx.send(Input::Frame(None));
            return;
        };
        let mut version = String::new();
        loop {
            let mut params = serde_json::json!({});
            if !frame_client.is_empty() {
                params["client"] = serde_json::json!(frame_client);
            }
            if !version.is_empty() {
                params["after"] = serde_json::json!(version);
            }
            let line = frames.call("view.frame", &params.to_string()).ok();
            if let Some(line) = &line {
                version = json_field(line, "version");
            }
            let failed = line.is_none();
            if tx.send(Input::Frame(line)).is_err() || failed {
                return;
            }
        }
    });
    let mut stdout = io::stdout();
    let _ = stdout.write_all(b"\x1b[?25l\x1b[2J");
    let mut last = String::new();
    // The program's kitty keyboard flags, as last pushed to the host (M33).
    let mut mirrored = 0u8;
    loop {
        let line = match rx.recv() {
            Ok(Input::Keys(bytes)) => {
                let keys = String::from_utf8_lossy(&bytes);
                let params = serde_json::json!({"keys": keys}).to_string();
                if rpc.call("view.input", &params).is_err() {
                    restore_cursor(&mut stdout, mirrored);
                    drop(raw);
                    return ExitCode::SUCCESS;
                }
                continue;
            }
            Ok(Input::Frame(Some(line))) => line,
            Ok(Input::Frame(None)) | Err(_) => {
                restore_cursor(&mut stdout, mirrored);
                drop(raw);
                return ExitCode::SUCCESS;
            }
        };
        if let Some((text, history, status)) = frame(&line) {
            let images = if kitty {
                shown_images(&line, Live::layout(rows).0)
            } else {
                Vec::new()
            };
            let listed = serde_json::to_string(&images).unwrap_or_default();
            let links = frame_links(&line);
            let view = format!("{text}\n{status}\n{}\n{links:?}", history.join("\n"));
            if view != last || listed != placed {
                draw(&mut stdout, &text, &links, &history, &status, rows);
                if kitty {
                    place_images(&mut stdout, &mut rpc, &client, &images);
                }
                last = view;
                placed = listed;
            }
            if kitty {
                let flags = frame_kitty_flags(&line);
                if flags != mirrored {
                    let _ = stdout.write_all(host_kitty_flags(mirrored, flags).as_bytes());
                    let _ = stdout.flush();
                    mirrored = flags;
                }
            }
        }
    }
}

/// The host terminal speaks Kitty graphics, so the view can pass images through (M30).
fn kitty_host() -> bool {
    env::var("TERM").is_ok_and(|term| term == "xterm-kitty")
        || env::var_os("KITTY_WINDOW_ID").is_some()
        || env::var("TERM_PROGRAM").is_ok_and(|program| {
            program.eq_ignore_ascii_case("ghostty") || program.eq_ignore_ascii_case("wezterm")
        })
}

/// The images of the pane whose text the view draws, on its visible rows.
fn shown_images(line: &str, grid_rows: u16) -> Vec<serde_json::Value> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
        return Vec::new();
    };
    let result = &value["result"];
    result["images"]
        .as_array()
        .map(|images| {
            images
                .iter()
                .filter(|image| image["pane"] == result["text_pane"])
                .filter(|image| {
                    image["row"]
                        .as_u64()
                        .is_some_and(|row| row < u64::from(grid_rows))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// Clears the host's images, then sends each one at its cell, in 4096-byte chunks.
fn place_images(
    stdout: &mut impl Write,
    rpc: &mut Rpc,
    client: &str,
    images: &[serde_json::Value],
) {
    let mut out = String::from("\x1b7\x1b_Ga=d,q=2\x1b\\");
    for image in images {
        let params =
            serde_json::json!({"client": client, "pane": image["pane"], "id": image["id"]});
        let Ok(reply) = rpc.call("view.image", &params.to_string()) else {
            continue;
        };
        let reply: serde_json::Value = serde_json::from_str(&reply).unwrap_or_default();
        let Some(data) = reply["result"]["bytes"].as_str() else {
            continue;
        };
        let row = image["row"].as_u64().unwrap_or(0) + 1;
        let col = image["col"].as_u64().unwrap_or(0) + 1;
        out.push_str(&format!("\x1b[{row};{col}H"));
        let chunks: Vec<&[u8]> = data.as_bytes().chunks(4096).collect();
        for (index, chunk) in chunks.iter().enumerate() {
            let more = u8::from(index + 1 < chunks.len());
            let chunk = String::from_utf8_lossy(chunk);
            if index == 0 {
                out.push_str(&format!(
                    "\x1b_Ga=T,C=1,q=2,f={},s={},v={},m={more};{chunk}\x1b\\",
                    image["format"], image["width"], image["height"]
                ));
            } else {
                out.push_str(&format!("\x1b_Gm={more};{chunk}\x1b\\"));
            }
        }
    }
    out.push_str("\x1b8");
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
}

fn frame(line: &str) -> Option<(String, Vec<String>, String)> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let result = value.get("result")?;
    let text = result.get("text")?.as_str()?.to_string();
    let status = result
        .get("status")
        .and_then(|status| status.as_str())
        .unwrap_or("")
        .to_string();
    let mut chrome = frame_chrome(result);
    if result.get("secret").and_then(|on| on.as_bool()) == Some(true) {
        chrome = format!("[echo off: input not logged] {chrome}")
            .trim()
            .to_string();
    }
    let status = if chrome.is_empty() {
        status
    } else {
        format!("{status}  {chrome}")
    };
    let history = result
        .get("history")
        .and_then(|history| history.as_array())
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Some((text, history, status))
}

fn frame_chrome(result: &serde_json::Value) -> String {
    let mut parts = Vec::new();
    if let Some(tree) = result.get("tree").and_then(|tree| tree.as_array()) {
        for pane in tree {
            let id = pane.get("id").and_then(|id| id.as_str()).unwrap_or("");
            let Some(occupants) = pane.get("occupants").and_then(|row| row.as_array()) else {
                continue;
            };
            for occupant in occupants {
                let name = occupant
                    .get("name")
                    .and_then(|name| name.as_str())
                    .unwrap_or("");
                let state = occupant
                    .get("state")
                    .and_then(|state| state.as_str())
                    .unwrap_or("");
                parts.push(format!("{id} {name} {state}"));
            }
        }
    }
    if let Some(asks) = result.get("asks").and_then(|asks| asks.as_array()) {
        for ask in asks {
            let prompt = ask
                .get("prompt")
                .and_then(|prompt| prompt.as_str())
                .unwrap_or("");
            if !prompt.is_empty() {
                parts.push(format!("ask {prompt}"));
            }
        }
    }
    parts.join("  ")
}

fn json_field(text: &str, key: &str) -> String {
    let pattern = format!("\"{key}\":\"");
    let Some(start) = text.find(&pattern) else {
        return String::new();
    };
    let start = start + pattern.len();
    let Some(end) = text[start..].find('"') else {
        return String::new();
    };
    text[start..start + end].to_string()
}

/// Shows the cursor and pops the kitty flags this view pushed to the host.
fn restore_cursor(stdout: &mut impl Write, mirrored: u8) {
    if mirrored != 0 {
        let _ = stdout.write_all(host_kitty_flags(mirrored, 0).as_bytes());
    }
    let _ = stdout.write_all(b"\x1b[?25h");
    let _ = stdout.flush();
}

/// The bytes that move a kitty-keyboard host from `from` flags to `to` (M33).
fn host_kitty_flags(from: u8, to: u8) -> String {
    match (from, to) {
        (0, to) => format!("\x1b[>{to}u"),
        (_, 0) => "\x1b[<u".to_string(),
        (_, to) => format!("\x1b[={to};1u"),
    }
}

fn frame_kitty_flags(line: &str) -> u8 {
    serde_json::from_str::<serde_json::Value>(line)
        .ok()
        .and_then(|value| value["result"]["kitty_flags"].as_u64())
        .and_then(|flags| u8::try_from(flags).ok())
        .unwrap_or(0)
}

/// `view.frame` link spans: row, start and end char offsets, URL.
fn frame_links(line: &str) -> Vec<(usize, usize, usize, String)> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
        return Vec::new();
    };
    let Some(spans) = value["result"]["links"].as_array() else {
        return Vec::new();
    };
    spans
        .iter()
        .filter_map(|span| {
            let at = |key: &str| span[key].as_u64().and_then(|n| usize::try_from(n).ok());
            // A URL comes from the program. Control bytes would escape the OSC.
            let url: String = span["url"]
                .as_str()?
                .chars()
                .filter(|ch| !ch.is_control())
                .collect();
            Some((at("row")?, at("start")?, at("end")?, url))
        })
        .collect()
}

/// `line` with each link span on `row` wrapped in OSC 8, so the host opens it
/// only on its own modifier click.
fn linked(line: &str, row: usize, links: &[(usize, usize, usize, String)]) -> String {
    let mut out = String::new();
    for (at, ch) in line.chars().enumerate() {
        for (_, start, _, url) in links.iter().filter(|link| link.0 == row) {
            if *start == at {
                out.push_str(&format!("\x1b]8;;{url}\x1b\\"));
            }
        }
        out.push(ch);
        if links.iter().any(|link| link.0 == row && link.2 == at + 1) {
            out.push_str("\x1b]8;;\x1b\\");
        }
    }
    out
}

fn ensure_server(socket: &Path, rows: u16, cols: u16) {
    if UnixStream::connect(socket).is_ok() {
        return;
    }
    let exe = env::current_exe().expect("current exe");
    let mut cmd = Command::new(exe);
    cmd.arg("serve")
        .env("PTYRA_SOCKET", socket)
        .env("PTYRA_ROWS", rows.to_string())
        .env("PTYRA_COLS", cols.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn().expect("serve");
    thread::spawn(move || {
        let _ = child.wait();
    });
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        if UnixStream::connect(socket).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn server_size() -> (u16, u16) {
    let rows = env::var("PTYRA_ROWS")
        .ok()
        .and_then(|value| value.parse().ok());
    let cols = env::var("PTYRA_COLS")
        .ok()
        .and_then(|value| value.parse().ok());
    match (rows, cols) {
        (Some(rows), Some(cols)) if rows > 0 && cols > 0 => (rows, cols),
        _ => (24, 80),
    }
}

struct Rpc {
    write: UnixStream,
    read: BufReader<UnixStream>,
}

impl Rpc {
    fn connect(socket: &Path) -> io::Result<Self> {
        let stream = UnixStream::connect(socket)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let read = BufReader::new(stream.try_clone()?);
        Ok(Self {
            write: stream,
            read,
        })
    }

    fn call(&mut self, method: &str, params: &str) -> io::Result<String> {
        let id = 1;
        writeln!(
            self.write,
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":{method:?},\"params\":{params}}}"
        )?;
        self.write.flush()?;
        let mut line = String::new();
        loop {
            line.clear();
            match self.read.read_line(&mut line) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "server closed",
                    ))
                }
                Ok(_) => return Ok(line.trim_end().to_string()),
                Err(err) if err.kind() == io::ErrorKind::TimedOut => continue,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => continue,
                Err(err) => return Err(err),
            }
        }
    }
}

struct PidFile {
    path: PathBuf,
}

impl PidFile {
    fn create(socket: &Path) -> Self {
        let path = PathBuf::from(format!("{}.pid", socket.display()));
        let _ = fs::write(&path, std::process::id().to_string());
        Self { path }
    }
}

impl Drop for PidFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn control_path() -> PathBuf {
    match env::var("PTYRA_SOCKET") {
        Ok(path) if !path.is_empty() => PathBuf::from(path),
        _ => PathBuf::from(format!("/tmp/ptyra-{}.sock", std::process::id())),
    }
}

struct ControlSocket {
    path: PathBuf,
    listener: Option<UnixListener>,
}

fn serve_control(path: &Path) -> ControlSocket {
    ControlSocket {
        path: path.to_path_buf(),
        listener: bind_user_socket(path).ok(),
    }
}

fn stored_account(root: &Path) -> Option<String> {
    let from_env = env::var("PTYRA_ACCOUNT")
        .ok()
        .filter(|name| !name.is_empty());
    if let Some(name) = from_env {
        let _ = fs::write(root.join("account"), &name);
        return Some(name);
    }
    fs::read_to_string(root.join("account"))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|name| !name.is_empty())
}

fn accept_control(
    listener: UnixListener,
    tx: Sender<(String, Sender<String>)>,
    account: Option<String>,
    wake: Arc<Wake>,
) {
    for conn in listener.incoming().flatten() {
        let tx = tx.clone();
        let account = account.clone();
        let wake = Arc::clone(&wake);
        thread::spawn(move || {
            ptyra::interactive();
            handle_conn(conn, tx, account, wake)
        });
    }
}

fn presented_account(line: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    if value.get("method").is_some() {
        return None;
    }
    value
        .get("account")
        .and_then(|account| account.as_str())
        .filter(|account| !account.is_empty())
        .map(str::to_string)
}

fn handle_conn(
    conn: UnixStream,
    tx: Sender<(String, Sender<String>)>,
    account: Option<String>,
    wake: Arc<Wake>,
) {
    let mut write = match conn.try_clone() {
        Ok(write) => write,
        Err(_) => return,
    };
    let mut lines = BufReader::new(conn);
    let mut line = String::new();
    if let Some(account) = account {
        line.clear();
        match lines.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                if presented_account(&line).as_deref() != Some(account.as_str()) {
                    let _ = write.write_all(b"{\"error\":\"Rejected\"}\n");
                    return;
                }
                let ack = format!("{{\"account\":\"{account}\"}}\n");
                if write.write_all(ack.as_bytes()).is_err() {
                    return;
                }
                let _ = write.flush();
            }
        }
    }
    loop {
        line.clear();
        match lines.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                let (reply_tx, reply_rx) = mpsc::channel();
                if tx.send((line.trim_end().to_string(), reply_tx)).is_err() {
                    return;
                }
                wake.wake();
                let Ok(response) = reply_rx.recv_timeout(Duration::from_secs(65)) else {
                    return;
                };
                if write.write_all(response.as_bytes()).is_err() || write.write_all(b"\n").is_err()
                {
                    return;
                }
                let _ = write.flush();
            }
        }
    }
}

impl ControlSocket {
    fn take_listener(&mut self) -> Option<UnixListener> {
        self.listener.take()
    }
}

impl Drop for ControlSocket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

struct Held {
    wait: PendingWait,
    reply: Sender<String>,
    deadline: Instant,
}

fn settle(held: &mut Vec<Held>, bus: &Bus, alt: bool, mouse: bool) {
    let now = Instant::now();
    held.retain(|item| {
        if let Some(response) = bus.poll_wait(&item.wait, alt, mouse) {
            let _ = item.reply.send(response);
            return false;
        }
        if now >= item.deadline {
            let _ = item.reply.send(bus.timeout_reply(&item.wait));
            return false;
        }
        true
    });
}

fn draw(
    stdout: &mut impl Write,
    text: &str,
    links: &[(usize, usize, usize, String)],
    history: &[String],
    status: &str,
    rows: u16,
) {
    let (grid_rows, history_rows) = Live::layout(rows);
    let mut out = String::from("\x1b[H");
    for (index, line) in text.split('\n').take(usize::from(grid_rows)).enumerate() {
        let line = linked(line, index, links);
        out.push_str(&format!("\x1b[{};1H{}\x1b[K", index + 1, line));
    }
    for slot in 0..usize::from(history_rows) {
        let line = history.get(slot).map(String::as_str).unwrap_or("");
        let row = grid_rows + 1 + u16::try_from(slot).unwrap_or(0);
        out.push_str(&format!("\x1b[{row};1H{line}\x1b[K"));
    }
    if rows > 1 {
        out.push_str(&format!("\x1b[{rows};1H\x1b[7m{status}\x1b[27m\x1b[K"));
    }
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
}

fn window_size() -> (u16, u16) {
    let mut size = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut size) } == -1 || size.ws_row == 0 {
        return (24, 80);
    }
    (size.ws_row, size.ws_col)
}

struct RawTerm {
    original: libc::termios,
}

impl RawTerm {
    fn enter() -> Self {
        let mut original = unsafe { std::mem::zeroed() };
        unsafe {
            libc::tcgetattr(0, &mut original);
            let mut raw = original;
            raw.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG | libc::IEXTEN);
            raw.c_iflag &= !(libc::IXON | libc::ICRNL | libc::BRKINT | libc::INPCK | libc::ISTRIP);
            raw.c_oflag &= !libc::OPOST;
            raw.c_cc[libc::VMIN] = 1;
            raw.c_cc[libc::VTIME] = 0;
            libc::tcsetattr(0, libc::TCSANOW, &raw);
        }
        Self { original }
    }
}

impl Drop for RawTerm {
    fn drop(&mut self) {
        unsafe {
            libc::tcsetattr(0, libc::TCSANOW, &self.original);
        }
    }
}
