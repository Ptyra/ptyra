use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use portable_pty::{native_pty_system, CommandBuilder, ExitStatus, PtySize};

use crate::frame::{self, ServerFrame};
use crate::Screen;

/// Marks this thread as doing what the user is waiting on, so the scheduler does not
/// put it behind background work (M36). A foreground app's main thread already is.
pub fn interactive() {
    #[cfg(target_os = "macos")]
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
}

/// Wakes a loop that sleeps until something happens (M36). A wake while the loop is
/// busy is kept, so the next sleep returns at once and nothing is missed.
#[derive(Default)]
pub struct Wake {
    pending: Mutex<bool>,
    signal: Condvar,
}

impl Wake {
    pub fn wake(&self) {
        *self.pending.lock().expect("wake") = true;
        self.signal.notify_one();
    }

    /// Sleeps until a wake, or until `timeout` if one is given.
    pub fn wait(&self, timeout: Option<Duration>) {
        let mut pending = self.pending.lock().expect("wake");
        while !*pending {
            match timeout {
                Some(timeout) => {
                    let (guard, result) = self.signal.wait_timeout(pending, timeout).expect("wake");
                    pending = guard;
                    if result.timed_out() {
                        break;
                    }
                }
                None => pending = self.signal.wait(pending).expect("wake"),
            }
        }
        *pending = false;
    }
}

/// A pane whose reader keeps the child moving when the client is not reading.
pub struct PtyPane {
    screen: Arc<Mutex<Screen>>,
    rows: u16,
    exit_rx: Receiver<Result<ExitStatus, std::io::Error>>,
    reader: Option<JoinHandle<()>>,
    writer: Box<dyn Write + Send>,
    _master: Box<dyn portable_pty::MasterPty + Send>,
    /// Reads fed to the emulator, for the seq of a snapshot taken later.
    reads: Arc<AtomicU64>,
    wake_rx: Receiver<()>,
    pid: u32,
    events: Arc<Mutex<Vec<OutEvent>>>,
}

/// Pane output after OSC 7701 is stripped, in arrival order (M44).
pub enum OutEvent {
    Bytes(Vec<u8>),
    Report(Vec<u8>),
}

impl PtyPane {
    pub fn spawn(rows: u16, cols: u16, shell_command: &str) -> Self {
        let mut cmd = CommandBuilder::new("sh");
        cmd.arg("-c");
        cmd.arg(shell_command);
        Self::start(rows, cols, cmd).expect("spawn")
    }

    /// The user's shell, as the process on the pty. `TERM` is `xterm-256color`.
    pub fn spawn_shell(rows: u16, cols: u16, shell: &str) -> Self {
        let mut cmd = CommandBuilder::new(shell);
        cmd.arg("-i");
        cmd.env("TERM", "xterm-256color");
        Self::start(rows, cols, cmd).expect("spawn")
    }

    #[allow(clippy::result_unit_err)] // the only failure is "did not spawn"; the caller marks the pane aborted
    pub fn start(rows: u16, cols: u16, cmd: CommandBuilder) -> Result<Self, ()> {
        Self::start_woken(rows, cols, cmd, None)
    }

    /// As `start`, and each read and the child's exit wake `wake`.
    #[allow(clippy::result_unit_err)]
    pub fn start_woken(
        rows: u16,
        cols: u16,
        cmd: CommandBuilder,
        wake: Option<Arc<Wake>>,
    ) -> Result<Self, ()> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("openpty");
        // Agents run their hooks without a controlling terminal, so a report goes to the
        // pane's terminal by path (M44).
        let mut cmd = cmd;
        if let Some(name) = pair.master.tty_name() {
            cmd.env("PTYRA_TTY", name);
        }
        let mut child = match pair.slave.spawn_command(cmd) {
            Ok(child) => child,
            Err(_) => return Err(()),
        };
        let pid = child.process_id().unwrap_or(0);
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader().expect("reader");
        let writer = pair.master.take_writer().expect("writer");
        let screen = Arc::new(Mutex::new(Screen::new(rows, cols)));
        let screen_for_reader = Arc::clone(&screen);
        let events = Arc::new(Mutex::new(Vec::new()));
        let events_for_reader = Arc::clone(&events);
        let reads = Arc::new(AtomicU64::new(0));
        let reads_for_reader = Arc::clone(&reads);
        let (wake_tx, wake_rx): (SyncSender<()>, Receiver<()>) = mpsc::sync_channel(1);

        let wake_for_exit = wake.clone();
        let reader_handle = thread::spawn(move || {
            interactive();
            let mut buf = [0u8; 4096];
            let mut splitter = crate::report::Splitter::default();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        // The screen first: output the loop has taken is always on the
                        // screen it reads next, so a pass never reads a screen older
                        // than the output it saw (M36). No snapshot here: one is built
                        // when a client takes a frame. OSC 7701 never reaches the
                        // emulator or the log (M44).
                        let parts = splitter.scan(&buf[..n]);
                        let mut clean = Vec::new();
                        let mut batch = Vec::new();
                        for part in parts {
                            match part {
                                crate::report::Part::Text(text) => {
                                    clean.extend_from_slice(&text);
                                    match batch.last_mut() {
                                        Some(OutEvent::Bytes(prev)) => {
                                            prev.extend_from_slice(&text)
                                        }
                                        _ => batch.push(OutEvent::Bytes(text)),
                                    }
                                }
                                crate::report::Part::Report(body) => {
                                    batch.push(OutEvent::Report(body));
                                }
                            }
                        }
                        if !clean.is_empty() {
                            screen_for_reader.lock().expect("screen").feed(&clean);
                        }
                        if !batch.is_empty() {
                            events_for_reader.lock().expect("events").extend(batch);
                        }
                        reads_for_reader.fetch_add(1, Ordering::Relaxed);
                        // A full wake slot must not stop this read.
                        let _ = wake_tx.try_send(());
                        if let Some(wake) = &wake {
                            wake.wake();
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        });

        let (exit_tx, exit_rx) = mpsc::channel();
        thread::spawn(move || {
            let status = child.wait();
            let _ = exit_tx.send(status);
            if let Some(wake) = wake_for_exit {
                wake.wake();
            }
        });

        Ok(Self {
            screen,
            rows,
            exit_rx,
            reader: Some(reader_handle),
            writer,
            _master: pair.master,
            reads,
            wake_rx,
            pid,
            events,
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The newest snapshot, if the reader has published one since the last take.
    /// A client that fell behind still gets one frame, and it is the current screen.
    pub fn next_frame(&self) -> Option<Vec<u8>> {
        self.wake_rx.try_recv().ok()?;
        let seq = self.reads.load(Ordering::Relaxed);
        let snapshot = self.screen.lock().expect("screen").snapshot("pty", seq);
        frame::encode(&ServerFrame::Snapshot(snapshot)).ok()
    }

    /// True once, when the child has exited. Unlike `wait_timeout` it never joins the
    /// reader, which a background process holding the PTY open could block.
    pub fn try_exited(&mut self) -> bool {
        self.exit_rx.try_recv().is_ok()
    }

    /// A descendant can keep the slave open after the shell exits.
    pub fn wait_child(&self, timeout: Duration) -> Option<ExitStatus> {
        self.exit_rx.recv_timeout(timeout).ok().and_then(Result::ok)
    }

    pub fn wait_timeout(&mut self, timeout: Duration) -> Option<ExitStatus> {
        let status = self.wait_child(timeout);
        if status.is_some() {
            if let Some(handle) = self.reader.take() {
                let _ = handle.join();
            }
        }
        status
    }

    /// The pane's Kitty image side table (M30).
    pub fn images(&self) -> Vec<crate::kitty::Image> {
        self.screen.lock().expect("screen").images()
    }

    /// Pty output since the last take, including shell-integration markers, without
    /// OSC 7701 reports (M44).
    pub fn take_output(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for event in self.take_events() {
            if let OutEvent::Bytes(bytes) = event {
                out.extend(bytes);
            }
        }
        out
    }

    /// Stripped output and reports, in the order they arrived (M44).
    pub fn take_events(&self) -> Vec<OutEvent> {
        std::mem::take(&mut *self.events.lock().expect("events"))
    }

    /// The pane's M33 state: progress, pointer shape, kitty flags, sync, links.
    pub fn vt_state(&self) -> crate::VtState {
        self.screen.lock().expect("screen").vt_state()
    }

    /// A mode 2026 update is holding grid frames (M33).
    pub fn held(&self) -> bool {
        self.screen.lock().expect("screen").held()
    }

    /// The pane's emulator, shared with the bus for `view.inspect` (M35).
    pub fn screen_handle(&self) -> Arc<Mutex<Screen>> {
        Arc::clone(&self.screen)
    }

    /// Runs `f` under the screen lock, so a check and a snapshot see one state.
    /// `f` must not block: the PTY reader waits for this lock.
    pub fn with_screen<R>(&self, f: impl FnOnce(&Screen) -> R) -> R {
        f(&self.screen.lock().expect("screen"))
    }

    /// Sets the size owner's appearance, and writes a mode 2031 report if the
    /// program asked for one. Returns what was written.
    pub fn set_appearance(&mut self, dark: Option<bool>) -> Vec<u8> {
        let report = self.screen.lock().expect("screen").set_appearance(dark);
        if !report.is_empty() {
            self.write_all(&report);
        }
        report
    }

    pub fn alternate_screen(&self) -> bool {
        self.screen.lock().expect("screen").alternate_screen()
    }

    pub fn mouse_tracking(&self) -> bool {
        self.screen.lock().expect("screen").mouse_tracking()
    }

    /// The size owner's new size: the emulator first, then the PTY, so the shell's
    /// redraw after SIGWINCH lands on the new grid (M34).
    pub fn resize(&mut self, rows: u16, cols: u16) {
        if rows == 0 || cols == 0 {
            return;
        }
        self.screen.lock().expect("screen").resize(rows, cols);
        let _ = self._master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        });
        self.rows = rows;
    }

    /// Writes the emulator's replies to the program and returns them (M33). The main
    /// loop calls this, so the PTY reader never writes.
    pub fn write_replies(&mut self) -> Vec<u8> {
        let replies = self.screen.lock().expect("screen").take_replies();
        if !replies.is_empty() {
            self.write_all(&replies);
        }
        replies
    }

    pub fn write_all(&mut self, bytes: &[u8]) {
        let _ = self.writer.write_all(bytes);
        let _ = self.writer.flush();
    }

    /// The process group that reads the terminal, or none while the pane's shell does.
    pub fn front(&self) -> Option<i32> {
        let fd = self._master.as_raw_fd()?;
        // SAFETY: tcgetpgrp reads a valid fd and returns -1 on failure.
        let front = unsafe { libc::tcgetpgrp(fd) };
        (front > 0 && front as u32 != self.pid).then_some(front)
    }

    /// `front`, or none while that group is only a shell which a program or script left there.
    pub fn program_in_front(&self) -> Option<i32> {
        self.front().filter(|group| runs_a_program(*group))
    }

    /// True while the program has echo off for line input, as a password prompt does.
    /// This is a fact read from the PTY, not a guess from the screen. A raw-mode program
    /// (an editor, zle, a local ssh session) has canonical mode off and is not counted.
    pub fn secret_input(&self) -> bool {
        let Some(fd) = self._master.as_raw_fd() else {
            return false;
        };
        let mut termios = std::mem::MaybeUninit::<libc::termios>::zeroed();
        // SAFETY: tcgetattr fills the termios struct for a valid fd and reports failure otherwise.
        if unsafe { libc::tcgetattr(fd, termios.as_mut_ptr()) } != 0 {
            return false;
        }
        // SAFETY: tcgetattr returned 0, so the struct is initialized.
        let flags = unsafe { termios.assume_init() }.c_lflag;
        flags & libc::ECHO == 0 && flags & libc::ICANON != 0
    }

    pub fn screen_text(&self) -> String {
        self.screen_text_alt().0
    }

    /// The screen text and whether it is the alternate screen, read under one lock:
    /// the reader can switch screens between two separate reads.
    pub fn screen_text_alt(&self) -> (String, bool) {
        let screen = self.screen.lock().expect("screen");
        let text = (0..self.rows)
            .map(|row| screen.row(row))
            .collect::<Vec<_>>()
            .join("\n");
        (text, screen.alternate_screen())
    }

    /// The server is stopping. The child gets one SIGHUP, which is what closing
    /// its controlling terminal does. A second signal would interrupt the trap.
    pub fn hangup(&self) {
        if self.pid == 0 {
            return;
        }
        let pid = self.pid as i32;
        unsafe {
            if libc::kill(-pid, libc::SIGHUP) != 0 {
                libc::kill(pid, libc::SIGHUP);
            }
        }
    }
}

impl Drop for PtyPane {
    fn drop(&mut self) {
        self.hangup();
    }
}

/// True when something other than a shell is in this process group. A group that cannot be
/// read counts as a shell, since a chat message must never reach one.
fn runs_a_program(group: i32) -> bool {
    const SHELLS: [&str; 13] = [
        "sh", "bash", "zsh", "fish", "nu", "elvish", "dash", "ksh", "tcsh", "csh", "ash",
        "busybox", "pwsh",
    ];
    group_programs(group)
        .iter()
        .any(|name| !SHELLS.contains(&name.as_str()))
}

/// The file name of the program each process in the group runs. A script counts as its shell.
#[cfg(target_os = "macos")]
fn group_programs(group: i32) -> Vec<String> {
    let mut pids = [0i32; 256];
    // SAFETY: the buffer and its size in bytes match. Unused entries stay 0.
    unsafe {
        libc::proc_listpgrppids(
            group,
            pids.as_mut_ptr().cast(),
            std::mem::size_of_val(&pids) as i32,
        )
    };
    let read = |pid: i32| {
        let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: both calls write at most the given size and return the length, or 0 or less.
        let mut len =
            unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        if len <= 0 {
            // An agent that updated itself no longer has a file at its path.
            len = unsafe { libc::proc_name(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        }
        let path = String::from_utf8_lossy(path.get(..usize::try_from(len).ok()?)?).into_owned();
        let name = path.rsplit('/').next()?;
        (!name.is_empty()).then(|| name.to_string())
    };
    pids.into_iter()
        .filter(|pid| *pid > 0)
        .filter_map(read)
        .collect()
}

#[cfg(target_os = "linux")]
fn group_programs(group: i32) -> Vec<String> {
    let read = |entry: std::fs::DirEntry| {
        let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
        // After the command: state ppid pgrp.
        let pgrp = stat.rsplit(')').next()?.split_whitespace().nth(2)?;
        if pgrp.parse() != Ok(group) {
            return None;
        }
        let exe = std::fs::read_link(entry.path().join("exe")).ok()?;
        let name = exe.file_name()?.to_string_lossy().into_owned();
        // An agent that updated itself no longer has a file at its path.
        Some(name.trim_end_matches(" (deleted)").to_string())
    };
    let Ok(all) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    all.flatten().filter_map(read).collect()
}
