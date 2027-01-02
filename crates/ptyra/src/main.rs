//! `ptyra` runs a shell on a pty and draws it on this terminal.
//! `ptyra dump <command>` runs one command and prints the screen.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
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
/// The write end of a pipe the terminal view reads when the host window changes.
static WINCH_PIPE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
    let fd = STOP_PIPE.load(Ordering::Relaxed);
    if fd >= 0 {
        unsafe { libc::write(fd, [1u8].as_ptr().cast(), 1) };
    }
}

extern "C" fn on_winch(_: libc::c_int) {
    let fd = WINCH_PIPE.load(Ordering::Relaxed);
    if fd >= 0 {
        unsafe { libc::write(fd, [1u8].as_ptr().cast(), 1) };
    }
}

use portable_pty::CommandBuilder;
use ptyra::frame::{self, GridDiff, RowSpan, ServerFrame, Snapshot};
use ptyra::integrate::ShellHooks;
use ptyra::{bind_user_socket, Bus, Fault, Flushed, Grid, Live, PendingWait, PtyPane, Wait, Wake};

mod bridge;
mod durable;

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("dump") => dump(args.collect()),
        Some("serve") => serve(),
        Some("bridge") if args.next().is_none() => match bridge::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("ptyra bridge: {e}");
                ExitCode::FAILURE
            }
        },
        Some("attach") => attach(),
        Some("window") => extension_run("window", &args.collect::<Vec<_>>()),
        Some("report") => report_cli(args.collect()),
        Some("hooks") => hooks_cli(args.next().as_deref()),
        Some("hook") => hook_cli(args.collect()),
        Some("extension") => extension_cli(args.collect()),
        Some(_) => {
            eprintln!("usage: ptyra [serve|bridge|attach|window|dump <command>|report <name> <state>|hooks claude|codex|grok|opencode|hook claude|codex|grok reply|question|alert|extension ...]");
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
            ensure_server(
                &socket,
                rows,
                cols,
                Command::new(env::current_exe().expect("current exe")),
            );
            eprintln!("control {}", socket.display());
            attach()
        }
    }
}

/// Writes one OSC 7701 report to `/dev/tty`. Missing token or tty: silent success.
fn report_cli(args: Vec<String>) -> ExitCode {
    let token = env::var("PTYRA_REPORT").unwrap_or_default();
    if token.is_empty() || args.len() < 2 {
        return ExitCode::SUCCESS;
    }
    write_report(&token, &args[0], &args[1]);
    ExitCode::SUCCESS
}

fn write_report(token: &str, name: &str, state: &str) {
    // An agent's hook has no controlling terminal: write to the pane's terminal by path.
    let path = env::var("PTYRA_TTY").unwrap_or_else(|_| "/dev/tty".to_string());
    let Ok(mut tty) = fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NOCTTY)
        .open(path)
    else {
        return;
    };
    let seq = format!("\x1b]7701;{token};{name};{state}\x07");
    let _ = tty.write_all(seq.as_bytes());
}

/// Reads one agent event and, for a Claude Code question, waits for a chat decision.
/// Prints nothing unless there is a decision. Missing server or token: silent success.
fn hook_cli(args: Vec<String>) -> ExitCode {
    let agent = args.first().map(String::as_str).unwrap_or("");
    let kind = args.get(1).map(String::as_str).unwrap_or("");
    if agent == "claude" && matches!(kind, "watch" | "watching") {
        hook_stopped(&args);
        return ExitCode::SUCCESS;
    }
    if !matches!(agent, "claude" | "codex" | "grok")
        || !matches!(kind, "reply" | "question" | "alert" | "guard")
    {
        return ExitCode::SUCCESS;
    }
    let token = env::var("PTYRA_REPORT").unwrap_or_default();
    let socket = env::var("PTYRA_SOCKET").unwrap_or_default();
    if token.is_empty() || socket.is_empty() {
        return ExitCode::SUCCESS;
    }
    let mut stdin = String::new();
    let _ = io::stdin().read_to_string(&mut stdin);
    let event: serde_json::Value = serde_json::from_str(&stdin).unwrap_or(serde_json::json!({}));
    if kind == "guard" {
        hook_guard(agent, &socket, &event);
        return ExitCode::SUCCESS;
    }
    let (tool, text) = if kind == "reply" {
        let field = if agent == "grok" {
            "lastAssistantMessage"
        } else {
            "last_assistant_message"
        };
        (
            None,
            event
                .get(field)
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .chars()
                // One extra character tells the server to discard an oversized reply.
                .take(200_001)
                .collect::<String>(),
        )
    } else {
        let tool = event
            .get("tool_name")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let text = event
            .get("tool_input")
            .map(|input| match input["command"].as_str() {
                // The person approves what they see, so the rest of the call is shown too.
                Some(command) if tool == "Bash" => {
                    let mut rest = input.clone();
                    if let Some(rest) = rest.as_object_mut() {
                        rest.remove("command");
                    }
                    match rest.as_object().is_some_and(|rest| !rest.is_empty()) {
                        true => format!("{command}\n{rest}"),
                        false => command.to_string(),
                    }
                }
                _ => input.to_string(),
            })
            .unwrap_or_default();
        (Some(tool), text)
    };
    if kind == "reply" && text.is_empty() {
        return ExitCode::SUCCESS;
    }
    let mut params = serde_json::json!({"token": token, "kind": kind, "text": text});
    if let Some(tool) = tool.filter(|tool| !tool.is_empty()) {
        params["tool"] = serde_json::json!(tool);
    }
    let Some(reply) = hook_rpc(&socket, "agent.event", &params) else {
        return ExitCode::SUCCESS;
    };
    if kind != "question" {
        return ExitCode::SUCCESS;
    }
    let Some(id) = reply["result"]["id"].as_str().map(str::to_string) else {
        return ExitCode::SUCCESS;
    };
    let deadline = Instant::now() + Duration::from_secs(600);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(500));
        let Some(decision) = hook_rpc(
            &socket,
            "agent.decision",
            &serde_json::json!({"token": token, "id": id}),
        ) else {
            return ExitCode::SUCCESS;
        };
        match decision["result"]["decision"].as_str() {
            Some("allow") => {
                println!(
                    "{}",
                    serde_json::json!({"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}})
                );
                return ExitCode::SUCCESS;
            }
            Some("deny") => {
                println!(
                    "{}",
                    serde_json::json!({"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"Denied from chat"}}})
                );
                return ExitCode::SUCCESS;
            }
            Some("closed") => return ExitCode::SUCCESS,
            None if decision.get("error").is_some() => return ExitCode::SUCCESS,
            _ => {}
        }
    }
    ExitCode::SUCCESS
}

fn hook_stopped(args: &[String]) {
    let token = env::var("PTYRA_REPORT").unwrap_or_default();
    let tty = env::var("PTYRA_TTY").unwrap_or_default();
    let Some(pid) = args
        .get(2)
        .and_then(|pid| pid.parse::<i32>().ok())
        .filter(|pid| *pid > 1)
    else {
        return;
    };
    if token.is_empty() || tty.is_empty() {
        return;
    }
    if args[1] == "watch" {
        let mut input = String::new();
        if io::stdin().read_to_string(&mut input).is_err() {
            return;
        }
        let Ok(event) = serde_json::from_str::<serde_json::Value>(&input) else {
            return;
        };
        let Some(path) = event["transcript_path"]
            .as_str()
            .map(Path::new)
            .filter(|path| path.is_absolute())
        else {
            return;
        };
        let length = match fs::metadata(path) {
            Ok(meta) => meta.len(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
            Err(_) => return,
        };
        let Ok(exe) = env::current_exe() else { return };
        let _ = Command::new(exe)
            .args(["hook", "claude", "watching", &pid.to_string()])
            .arg(path)
            .arg(length.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        return;
    }
    let Some(path) = args.get(3).map(Path::new).filter(|path| path.is_absolute()) else {
        return;
    };
    let Some(mut offset) = args.get(4).and_then(|length| length.parse::<u64>().ok()) else {
        return;
    };
    let mut stopped = false;
    loop {
        thread::sleep(Duration::from_millis(250));
        if unsafe { libc::kill(pid, 0) } == -1
            && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        {
            return;
        }
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return,
        };
        let Ok(meta) = file.metadata() else { return };
        if meta.len() < offset {
            offset = 0;
            stopped = false;
        }
        let mut was_stopped = stopped;
        let mut reader = BufReader::new(file);
        if reader.seek(SeekFrom::Start(offset)).is_err() {
            return;
        }
        let mut line = Vec::new();
        let mut partial = false;
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) => break,
                Ok(_) if line.last() != Some(&b'\n') => {
                    partial = true;
                    break;
                }
                Ok(length) => offset += length as u64,
                Err(_) => return,
            }
            match std::str::from_utf8(&line)
                .map(ptyra::stopped::entry)
                .unwrap_or(ptyra::stopped::Entry::Ignored)
            {
                ptyra::stopped::Entry::Stopped => stopped = true,
                ptyra::stopped::Entry::Other => {
                    stopped = false;
                    was_stopped = false;
                }
                ptyra::stopped::Entry::Ended => return,
                ptyra::stopped::Entry::Ignored => {}
            }
        }
        if was_stopped && stopped && !partial {
            write_report(&token, "claude", "idle");
            return;
        }
    }
}

fn hook_guard(agent: &str, socket: &str, event: &serde_json::Value) {
    use ptyra::guard::{Guards, Rule, Setting};
    if !matches!(
        event["tool_name"].as_str(),
        Some("Bash" | "run_terminal_command")
    ) {
        return;
    }
    let Some(command) = event["tool_input"]["command"].as_str() else {
        return;
    };
    let folder = event["tool_input"]["cwd"]
        .as_str()
        .filter(|folder| !folder.is_empty())
        .or_else(|| event["cwd"].as_str())
        .unwrap_or("");
    let cwd = if Path::new(folder).is_absolute() {
        PathBuf::from(folder)
    } else {
        let Ok(cwd) = env::current_dir() else { return };
        cwd
    };
    let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut temps = vec![PathBuf::from("/tmp"), PathBuf::from("/private/tmp")];
    if let Some(temp) = env::var_os("TMPDIR").filter(|temp| !temp.is_empty()) {
        temps.insert(0, PathBuf::from(temp));
    }
    let matched = ptyra::guard::matches(command, &cwd, &home, &temps);
    if matched.is_empty() {
        return;
    }
    let Some(reply) = hook_rpc(socket, "guard.get", &serde_json::json!({})) else {
        return;
    };
    if reply.get("error").is_some() {
        return;
    }
    let Ok(guards) = serde_json::from_value::<Guards>(reply["result"].clone()) else {
        return;
    };
    let Some((rule, setting)) = guards.decide(&matched) else {
        return;
    };
    let label = match rule {
        Rule::Disk => "Erase a disk",
        Rule::Delete => "Delete files outside the project folder",
        Rule::Push => "Force push",
        Rule::Discard => "Throw away uncommitted work",
    };
    let (decision, reason) = if setting == Setting::Ask && agent != "codex" {
        (
            "ask",
            format!("ptyra asks first: {label}. Change this in Settings, Guardrails."),
        )
    } else {
        let extra = if setting == Setting::Ask {
            " Codex cannot ask here."
        } else {
            ""
        };
        ("deny", format!("ptyra blocked this: {label}. Ask the user to run it or change Settings, Guardrails. Do not try another way.{extra}"))
    };
    println!(
        "{}",
        serde_json::json!({"hookSpecificOutput":{
            "hookEventName":"PreToolUse", "permissionDecision":decision, "permissionDecisionReason":reason
        }})
    );
}

fn hook_rpc(socket: &str, method: &str, params: &serde_json::Value) -> Option<serde_json::Value> {
    let stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    stream
        .set_write_timeout(Some(Duration::from_secs(1)))
        .ok()?;
    let mut writer = stream.try_clone().ok()?;
    writeln!(
        writer,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":1,"method": method, "params": params})
    )
    .ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

/// Prints hook configuration the user pastes. Never writes agent settings.
fn hooks_cli(agent: Option<&str>) -> ExitCode {
    match agent {
        Some("opencode") => {
            print!("{}", include_str!("../../../scripts/ptyra-opencode.js"));
            ExitCode::SUCCESS
        }
        Some("claude") => {
            let body = ptyra::report::claude_settings();
            println!(
                "{}",
                serde_json::to_string_pretty(&body).unwrap_or_default()
            );
            ExitCode::SUCCESS
        }
        Some("codex") => {
            // A pane's `codex` already passes these. Pasted, they need `codex --no-daemon`.
            let body = serde_json::json!({ "hooks": ptyra::report::codex_hooks() });
            println!(
                "{}",
                serde_json::to_string_pretty(&body).unwrap_or_default()
            );
            ExitCode::SUCCESS
        }
        Some("grok") => {
            let body = ptyra::report::grok_hooks();
            println!(
                "{}",
                serde_json::to_string_pretty(&body).unwrap_or_default()
            );
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: ptyra hooks claude|codex|grok|opencode");
            ExitCode::from(2)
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

/// A server started from inside Claude Code or Codex inherits that session's variables. Its panes
/// are new terminals, not part of that session: their agent would act as its child and report nothing.
fn leave_agent_session() {
    env::remove_var("CODEX_THREAD_ID");
    if env::var_os("CLAUDECODE").is_none_or(|value| value.is_empty()) {
        return;
    }
    for (name, _) in env::vars_os() {
        let text = name.to_string_lossy();
        if text.starts_with("CLAUDE_CODE_")
            || matches!(
                &*text,
                "CLAUDECODE"
                    | "CLAUDE_PID"
                    | "CLAUDE_EFFORT"
                    | "CLAUDE_AGENT_SDK_VERSION"
                    | "AI_AGENT"
            )
        {
            env::remove_var(&name);
        }
    }
}

/// macOS starts an app with room for 256 open files, and each pane on screen takes about 9.
/// Programs in the panes inherit the new limit.
fn raise_open_files() {
    // The most macOS has always accepted (`OPEN_MAX`).
    const ENOUGH: libc::rlim_t = 10240;
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: both calls only read or fill this struct, and a failure leaves the limit as it was.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) == 0 && limit.rlim_cur < ENOUGH {
            limit.rlim_cur = ENOUGH.min(limit.rlim_max);
            libc::setrlimit(libc::RLIMIT_NOFILE, &limit);
        }
    }
}

fn serve() -> ExitCode {
    raise_open_files();
    leave_agent_session();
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
        // Without SA_RESTART a signal landing on the stop-pipe reader ends its read
        // with EINTR, the reader exits, and the main loop never wakes to stop.
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut());
        libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut());
    }
    let socket_path = control_path();
    let state = durable::dir();
    let _ = fs::create_dir_all(&state);
    let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let socket = socket_path.to_str().unwrap_or("").to_string();
    let layout_path = state.join("layout.json");
    let mut bus = Bus::resume(&shell, &socket, env::current_dir().ok(), &layout_path);
    bus.set_state_dir(state.clone());
    let (listener, _pid) = match ptyra::bind_user_socket_with(&socket_path, || {
        use std::os::unix::fs::OpenOptionsExt;
        let path = state.join("view.secret");
        let temp = state.join(format!("view.secret.{}", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(bus.view_secret().as_bytes())?;
        fs::rename(temp, path)?;
        PidFile::create(&socket_path, &state)
    }) {
        Ok(bound) => bound,
        Err(e) => return listen_error(&socket_path, e),
    };
    let _control = ControlSocket(socket_path.clone());
    let account = stored_account(&state);
    let grid_path = grid_path(&std::process::id().to_string());
    let grid_listener = match bind_user_socket(&grid_path) {
        Ok(listener) => listener,
        Err(e) => return listen_error(&grid_path, e),
    };
    let _grid_socket = ControlSocket(grid_path);
    eprintln!("control {}", socket_path.display());
    let (rows, cols) = server_size();
    let hooks = ShellHooks::install();
    let (grid_rows, _) = Live::layout(rows);
    let mut store = durable::Store::open(&state, &mut bus);
    let mut panes: HashMap<String, PtyPane> = HashMap::new();
    // The server and every pane shell it starts, closed ones too: no view attaches
    // from their process trees or sessions (M39).
    let mut inside = vec![std::process::id() as i32];
    let mut primary = bus.primary().to_string();
    if let Some(name) = &account {
        bus.set_account(name);
    }
    bus.boot_extensions();
    let (ctrl_tx, ctrl_rx) = mpsc::channel::<ControlRequest>();
    let extensions = Arc::new(Mutex::new(ExtHub::new(
        state.clone(),
        Arc::clone(&wake),
        ctrl_tx.clone(),
    )));
    let control_account = account.clone();
    let control_wake = Arc::clone(&wake);
    thread::spawn(move || {
        accept_control(listener, ctrl_tx, control_account, control_wake);
    });
    let mut grid = Grid::open(&primary);
    if let Some(name) = &account {
        grid.set_account(name);
    }
    let (hello, hellos) = mpsc::channel();
    let hub = Arc::new(GridHub {
        hello,
        grid: Mutex::new(grid),
        outs: Mutex::new(HashMap::new()),
        resize: Mutex::new(HashMap::new()),
        wake: Arc::clone(&wake),
    });
    let grid_hub = Arc::clone(&hub);
    thread::spawn(move || accept_grid(grid_listener, grid_hub));
    let opened = Instant::now();
    let mut seq = 0u64;

    let mut held: Vec<Held> = Vec::new();
    // Panes with output or an exit this pass, and whether a call ran (M36).
    let mut touched: std::collections::HashSet<String> = std::collections::HashSet::new();
    let (git_tx, git_rx) = mpsc::channel::<(ptyra::WorktreeFinish, Sender<String>)>();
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
            if let Err(e) = bus.save_shutdown(&layout_path) {
                eprintln!("cannot save layout: {e}");
            }
            if let Err(e) = bus.save_scrollback(&state) {
                eprintln!("cannot save scrollback: {e}");
            }
            for pane in panes.values() {
                pane.hangup();
            }
            extensions.lock().expect("extensions").stop_all();
            let deadline = Instant::now() + Duration::from_secs(2);
            for pane in panes.values() {
                pane.wait_child(deadline.saturating_duration_since(Instant::now()));
            }
            break;
        }
        // The calls this pass answers. They see every pane's screen as it is now.
        let lines: Vec<ControlRequest> = ctrl_rx.try_iter().collect();
        bring_up(&mut bus, &mut panes, &hooks, &shell, grid_rows, cols, &wake);
        if bus.primary().is_empty() {
            bus.save_layout(&layout_path);
            if let Err(e) = bus.save_scrollback(&state) {
                eprintln!("cannot clear scrollback: {e}");
            }
            break;
        }
        if primary != bus.primary() {
            primary = bus.primary().to_string();

            stale.insert(primary.clone());
            last_read.remove(&primary);
        }
        // Panes are only added by bring_up and only removed below, so none is missed.
        for pane in panes.values() {
            if !inside.contains(&(pane.pid() as i32)) {
                inside.push(pane.pid() as i32);
            }
        }
        hub.follow_views(&bus, &mut seq);
        for (request, peer, reply) in hellos.try_iter() {
            let welcome = hub
                .grid
                .lock()
                .expect("grid")
                .hello_with_bus(&request, peer, Some(&bus));
            if let Ok(welcome) = &welcome {
                seq = seq.saturating_add(1);
                hub.grid
                    .lock()
                    .expect("grid")
                    .paint(&welcome.connection_id, seq, 0, "");
            }
            let _ = reply.send(welcome);
        }
        for (id, (rows, cols)) in hub.resize.lock().expect("resize").drain() {
            if let Some(pane) = panes.get_mut(&id) {
                pane.resize(rows, cols);
                stale.insert(id.clone());
                last_read.remove(&id);
            }
        }
        // A saved look repaints every pane, idle ones too (M63).
        if bus.take_repaint() {
            for id in panes.keys() {
                stale.insert(id.clone());
                last_read.remove(id);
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
            hub.grid.lock().expect("grid").forget_output(&id);
            stale.remove(&id);
            last_read.remove(&id);
            bus.note_images(&id, Vec::new());
        }
        let ids: Vec<String> = panes.keys().cloned().collect();
        let mut alt = false;
        let mut mouse = false;
        let now = u64::try_from(opened.elapsed().as_millis()).unwrap_or(u64::MAX);
        let at = store.out_len();
        for id in &ids {
            if let Some(pane) = panes.get(id) {
                bus.note_secret(id, pane.secret_input());
            }
            let Some((events, pane_alt, pane_mouse)) = panes.get_mut(id).map(|pane| {
                (
                    pane.take_events(),
                    pane.alternate_screen(),
                    pane.mouse_tracking(),
                )
            }) else {
                continue;
            };
            let output: Vec<u8> = events
                .iter()
                .filter_map(|event| match event {
                    ptyra::OutEvent::Bytes(bytes) => Some(bytes.as_slice()),
                    ptyra::OutEvent::Report(_) => None,
                })
                .flatten()
                .copied()
                .collect();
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
                panes.get(id).map(PtyPane::screen_text_alt)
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
            }
            if !output.is_empty() || text.is_some() {
                let mut grid = hub.grid.lock().expect("grid");
                if !output.is_empty() {
                    grid.append_output(id, &output);
                }
                seq = seq.saturating_add(1);
                for client in grid.ids_for(id) {
                    grid.paint(&client, seq, 0, "");
                }
            }
            for event in &events {
                match event {
                    ptyra::OutEvent::Bytes(bytes) => {
                        let typed = bus.feed(id, bytes);
                        if let Some(pane) = panes.get_mut(id).filter(|_| !typed.is_empty()) {
                            if pane.secret_input() {
                                store.redact_in(id);
                            } else {
                                store.append_in(&typed);
                            }
                            pane.write_all(&typed);
                        }
                    }
                    ptyra::OutEvent::Report(body) => {
                        let front = panes.get(id).and_then(PtyPane::front);
                        bus.note_front(id, front.and_then(peer::program_in));
                        bus.note_report(id, body);
                    }
                }
            }
            bus.note_flags(id, pane_alt, pane_mouse);
            if text.is_some() {
                if let Some(pane) = panes.get(id) {
                    let images = pane.images();
                    publish_images(&hub, id, &images);
                    bus.note_images(id, images);
                }
            }
            if let Some((text, text_alt)) = &text {
                bus.note_screen(id, text);
                bus.note_primary(id, text, *text_alt);
            }
            let clients = hub.grid.lock().expect("grid").ids_for(id);
            if !clients.is_empty() {
                panes[id].with_screen(|screen| publish_grid(&hub, screen, id, clients, now));
            }
        }
        // Blocks change on output, on an exit, or on a call. Only those panes are synced.
        for id in bus.open_ids() {
            if called || touched.contains(&id) {
                let rows = bus.take_dirty_blocks(&id);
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
            let rebuild = std::mem::take(&mut frames_dirty);
            frames_checked = now_frames;
            frames.retain_mut(|held| {
                if rebuild {
                    let (response, _) = bus.call(&held.line, alt, mouse);
                    if frame_version(&response).as_deref() != Some(held.after.as_str()) {
                        let _ = held.reply.send(response);
                        return false;
                    }
                }
                if now_frames < held.deadline {
                    return true;
                }
                let _ = held.reply.send(std::mem::take(&mut held.response));
                false
            });
        }
        touched.clear();
        called = false;
        for (finish, reply) in git_rx.try_iter() {
            let _ = reply.send(finish(&mut bus));
            called = true;
        }
        settle(&mut held, &bus, alt, mouse);
        let restart_due = {
            let mut hub = extensions.lock().expect("extensions");
            frames_dirty |= hub.tick(&mut bus);
            for job in bus.take_ext_jobs() {
                match job {
                    ptyra::ExtCmd::Start(name) => hub.start(&name, FIRST_BACKOFF, &mut bus),
                    ptyra::ExtCmd::Stop(name) => hub.stop(&name),
                }
            }
            hub.next_due()
        };
        for (line, reply, peer, origin) in lines {
            if origin.closed {
                bus.connection_closed(origin.conn);
                continue;
            }
            // The walk up the caller's process tree is only for the one call that needs it.
            let outside = line.contains("extension.register") && {
                let live: Vec<i32> = panes.values().map(|p| p.pid() as i32).collect();
                peer::outside(peer, &live, &inside, peer::info)
            };
            bus.set_origin(outside, origin.fd3.clone(), origin.conn);
            if let Some(call) = bus.claimed_call(&line) {
                let call = match call {
                    Ok(call) => call,
                    Err(refused) => {
                        let _ = reply.send(refused);
                        continue;
                    }
                };
                let hub = Arc::clone(&extensions);
                let wake = Arc::clone(&wake);
                thread::spawn(move || {
                    let response = ExtHub::forward_shared(&hub, &call);
                    let _ = reply.send(response);
                    wake.wake();
                });
                continue;
            }
            // A frame the caller already has is held until it changes (M36).
            if let Some(after) = frame_after(&line) {
                let (response, _) = bus.call(&line, alt, mouse);
                if frame_version(&response).as_deref() == Some(after.as_str()) {
                    frames.push(HeldFrame {
                        line,
                        after,
                        response,
                        reply,
                        deadline: Instant::now() + FRAME_HOLD,
                    });
                } else {
                    let _ = reply.send(response);
                }
                continue;
            }
            // A call can change any pane. The next pass runs at once and syncs them all.
            // An event poll only reads. Clients send one often, so it must not cost a pass.
            called |= !is_event_poll(&line);
            // A model call can take seconds. It runs beside the loop so panes keep painting.
            // So can an install, and `git worktree add` in a big repository.
            if let Some(job) = bus.worktree_job(&line).or_else(|| bus.install_job(&line)) {
                let tx = git_tx.clone();
                let wake = wake.clone();
                thread::spawn(move || {
                    let _ = tx.send((job(), reply));
                    wake.wake();
                });
                continue;
            }
            if let Some(job) = Bus::model_job(&line) {
                thread::spawn(move || {
                    let _ = reply.send(job());
                });
                continue;
            }
            if let Some(response) = store.replay(&line) {
                let _ = reply.send(response);
                continue;
            }
            match bus.start_wait(&line, alt, mouse) {
                Some(Ok(Wait::Ready(response))) => {
                    store.remember(&line, &response);
                    let write = bus.take_staged();
                    send_input(&mut store, &mut panes, &mut bus, &write);
                    let _ = reply.send(response);
                }
                Some(Ok(Wait::Pending(wait))) => {
                    let write = bus.take_staged();
                    send_input(&mut store, &mut panes, &mut bus, &write);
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
                    send_input(&mut store, &mut panes, &mut bus, &write);
                    let _ = reply.send(response);
                }
                None => {
                    // A chat message is checked against the terminal as it is now.
                    if line.contains("agent.send") {
                        note_terminals(&mut bus, &panes);
                    }
                    let (response, write) = bus.call_from(&line, alt, mouse, || {
                        let live: Vec<i32> = panes.values().map(|p| p.pid() as i32).collect();
                        peer::outside(peer, &live, &inside, peer::info)
                    });
                    hub.follow_views(&bus, &mut seq);
                    store.remember(&line, &response);
                    send_input(&mut store, &mut panes, &mut bus, &write);
                    let _ = reply.send(response);
                }
            }
        }
        for (id, pane) in &mut panes {
            if pane.try_exited() {
                bus.process_exited(id);
                store.sync(id, &bus.take_dirty_blocks(id), at);
                touched.insert(id.clone());
                called = true;
            }
        }
        // A chat paste gets its Enter once the agent has read it, if the agent is still there.
        if bus.chat_enter_at().is_some_and(|at| at <= Instant::now()) {
            note_terminals(&mut bus, &panes);
            for id in bus.due_chat_enters() {
                if let Some(pane) = panes.get_mut(&id) {
                    store.chat_in(&id, b"\r");
                    pane.write_all(b"\r");
                }
            }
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
        } else if frames_due || !stale.is_empty() || (frames_dirty && !frames.is_empty()) {
            Some(Duration::from_millis(16))
        } else {
            frames
                .iter()
                .map(|held| held.deadline.saturating_duration_since(Instant::now()))
                .min()
        };
        let enter_due = bus
            .chat_enter_at()
            .map(|at| at.saturating_duration_since(Instant::now()));
        wake.wait(
            timeout
                .into_iter()
                .chain(restart_due)
                .chain(enter_due)
                .min(),
        );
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
    /// The frame built when the call arrived, sent at the deadline if nothing changed.
    response: String,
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

/// `events.subscribe` with a cursor, which reads the log and changes nothing.
fn is_event_poll(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line).is_ok_and(|value| {
        value["method"] == "events.subscribe" && value["params"]["since"].is_u64()
    })
}

fn frame_version(response: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(response).ok()?;
    value["result"]["version"].as_str().map(str::to_string)
}

struct Out {
    tx: SyncSender<Vec<u8>>,
    last_sent: Option<(u64, Arc<ptyra::GridScreen>)>,
    /// The newest image seq queued to this client. A client that connects later gets
    /// the table as it is.
    images_sent: AtomicU64,
}

type GridHello = (
    String,
    Option<u32>,
    mpsc::Sender<Result<ptyra::Welcome, Fault>>,
);

impl GridHub {
    fn follow_views(&self, bus: &Bus, seq: &mut u64) {
        let outs = self.outs.lock().expect("outs");
        let mut grid = self.grid.lock().expect("grid");
        for id in grid.follow_views(bus) {
            if let Some(out) = outs.get(&id) {
                out.images_sent.store(0, Ordering::Relaxed);
                *seq = seq.saturating_add(1);
                grid.paint(&id, *seq, 0, "");
            }
        }
    }
}

struct GridHub {
    hello: mpsc::Sender<GridHello>,
    grid: Mutex<Grid>,
    outs: Mutex<HashMap<String, Out>>,
    /// The size owner's last resize, for the main loop to apply (M34).
    resize: Mutex<HashMap<String, (u16, u16)>>,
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
    size_grid_send_buffer(&conn);
    let Some(request) = read_client_line(&mut conn) else {
        return;
    };
    let mut writer = match conn.try_clone() {
        Ok(writer) => writer,
        Err(_) => return,
    };
    let (reply, rx) = mpsc::channel();
    if hub.hello.send((request, peer_uid(&conn), reply)).is_err() {
        return;
    }
    hub.wake.wake();
    let welcome = match rx.recv().unwrap_or(Err(Fault::Rejected)) {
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
        hub.grid
            .lock()
            .expect("grid")
            .disconnect(&welcome.connection_id);
        return;
    }
    let id = welcome.connection_id;
    hub.grid.lock().expect("grid").reconnect(&id);
    let (tx, rx) = mpsc::sync_channel(8);
    hub.outs.lock().expect("outs").insert(
        id.clone(),
        Out {
            tx,
            last_sent: None,
            images_sent: AtomicU64::new(0),
        },
    );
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
    hub.grid.lock().expect("grid").disconnect(&id);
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
        let outs = hub.outs.lock().expect("outs");
        let grid = hub.grid.lock().expect("grid");
        let Some(pane) = grid.pane_for(id) else {
            return;
        };
        let owner = grid
            .ids_for(pane)
            .into_iter()
            .find(|client| outs.contains_key(client));
        let dim = |key: &str| {
            size.get(key)
                .and_then(|n| n.as_u64())
                .and_then(|n| u16::try_from(n).ok())
        };
        if owner.as_deref() == Some(id) {
            if let (Some(rows), Some(cols)) = (dim("rows"), dim("cols")) {
                hub.resize
                    .lock()
                    .expect("resize")
                    .insert(pane.to_owned(), (rows, cols));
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
    let (raw_off, bytes) = {
        let grid = hub.grid.lock().expect("grid");
        let Some(pane) = grid.pane_for(id) else {
            return;
        };
        grid.pane_scrollback(pane, raw_off, max_bytes)
    };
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
    let ids = hub.grid.lock().expect("grid").ids_for(pane);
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

/// Runs under the pane's screen lock: an open mode 2026 update flushes nothing,
/// and the snapshot is built once, only if some client has a frame to flush.
fn publish_grid(hub: &GridHub, screen: &ptyra::Screen, pane: &str, ids: Vec<String>, now: u64) {
    if screen.held() {
        return;
    }
    let mut built = None;
    for id in ids {
        let Some((tx, last)) = hub
            .outs
            .lock()
            .expect("outs")
            .get(&id)
            .map(|out| (out.tx.clone(), out.last_sent.clone()))
        else {
            continue;
        };
        let Some(flushed) = hub.grid.lock().expect("grid").flush(&id, now) else {
            continue;
        };
        let screen = built.get_or_insert_with(|| Arc::new(screen.grid_screen(pane)));
        let Ok(bytes) = encode_flushed(screen, &flushed, last.as_ref()) else {
            hub.grid.lock().expect("grid").reconnect(&id);
            continue;
        };
        if tx.try_send(bytes).is_ok() {
            if let Some(out) = hub.outs.lock().expect("outs").get_mut(&id) {
                out.last_sent = Some((flushed.seq, Arc::clone(screen)));
            }
        } else {
            hub.grid.lock().expect("grid").reconnect(&id);
        }
    }
}

fn encode_flushed(
    screen: &ptyra::GridScreen,
    flushed: &Flushed,
    last: Option<&(u64, Arc<ptyra::GridScreen>)>,
) -> Result<Vec<u8>, frame::FrameError> {
    if let Some((base_seq, base)) = last.filter(|(_, base)| {
        flushed.kind == "diff"
            && base.pane == screen.pane
            && base.buffer == screen.buffer
            && base.rows.len() == screen.rows.len()
            && base.rows.first().map(|r| r.len()) == screen.rows.first().map(|r| r.len())
            && base.palette == screen.palette
    }) {
        let rows: Vec<_> = screen
            .rows
            .iter()
            .enumerate()
            .filter(|(y, row)| !Arc::ptr_eq(&base.rows[*y], row) && base.rows[*y] != **row)
            .map(|(y, cells)| RowSpan {
                y: y as u16,
                cells: cells.as_ref().clone(),
            })
            .collect();
        if rows.len() < screen.rows.len() {
            return frame::encode(&ServerFrame::GridDiff(GridDiff {
                pane: screen.pane.clone(),
                seq: flushed.seq,
                base_seq: *base_seq,
                buffer: screen.buffer.clone(),
                rows,
            }));
        }
    }
    frame::encode(&ServerFrame::Snapshot(Snapshot {
        seq: flushed.seq,
        pane: screen.pane.clone(),
        buffer: screen.buffer.clone(),
        rows: screen.rows.iter().map(|r| r.as_ref().clone()).collect(),
        palette: screen.palette.clone(),
    }))
}

fn scroll_frame(raw_off: u64, bytes: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(8 + bytes.len());
    payload.extend_from_slice(&raw_off.to_le_bytes());
    payload.extend_from_slice(bytes);
    frame::wrap(frame::SCROLLBACK, &payload).unwrap_or_default()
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

#[cfg(target_os = "linux")]
use peer::uid as peer_uid;

#[cfg(target_os = "macos")]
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

fn size_grid_send_buffer(stream: &UnixStream) {
    // A 200-column row takes about 27 KiB. Avoid waking the writer per KiB.
    let size: libc::c_int = 64 * 1024;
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
    let report = env.get("PTYRA_REPORT").cloned().unwrap_or_default();
    command.arg(ptyra::integrate::remote_command(skip, &nonce, &report));
    command.env("TERM", "xterm-256color");
    if let Some(dir) = cwd.filter(|dir| !dir.is_empty()) {
        command.cwd(dir);
    }
    command.env_remove("PTYRA_STATE");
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
    command.env_remove("PTYRA_STATE");
    for (key, value) in env {
        command.env(key, value);
    }
    PtyPane::start_woken(rows, cols.max(1), command, Some(Arc::clone(wake)))
}

/// Reads who holds each pane's terminal right now, for a chat message (M65).
fn note_terminals(bus: &mut Bus, panes: &HashMap<String, PtyPane>) {
    for (id, pane) in panes {
        bus.note_secret(id, pane.secret_input());
        bus.note_front(id, pane.front().and_then(peer::program_in));
    }
}

/// Writes input to the target pane and logs it to `pty_in`, unless the pane has echo off.
/// Then the bytes still reach the program, and the log gets only a redaction record.
fn send_input(
    store: &mut durable::Store,
    panes: &mut HashMap<String, PtyPane>,
    bus: &mut Bus,
    bytes: &[u8],
) {
    let chat = bus.take_chat_mark();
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
    } else if chat {
        store.chat_in(&target, bytes);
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

#[derive(Default)]
struct HostInput {
    pending: Vec<u8>,
    paste: Option<Vec<u8>>,
}

impl HostInput {
    fn push(&mut self, bytes: &[u8]) -> Vec<serde_json::Value> {
        let mut events = Vec::new();
        let mut keys = Vec::new();
        for &byte in bytes {
            let marker = if self.paste.is_some() {
                b"\x1b[201~"
            } else {
                b"\x1b[200~"
            };
            self.pending.push(byte);
            while !marker.starts_with(&self.pending) {
                let b = self.pending.remove(0);
                let dest = self.paste.as_mut().unwrap_or(&mut keys);
                // Keep one byte past the cap to reject the entire paste at its end.
                if dest.len() <= ptyra::frame::MAX_FRAME as usize {
                    dest.push(b);
                }
            }
            if self.pending == marker {
                self.pending.clear();
                if let Some(text) = self.paste.take() {
                    if text.len() <= ptyra::frame::MAX_FRAME as usize {
                        events.push(serde_json::json!({"paste": String::from_utf8_lossy(&text)}));
                    }
                } else {
                    if !keys.is_empty() {
                        events.push(serde_json::json!({"keys": String::from_utf8_lossy(&keys)}));
                        keys.clear();
                    }
                    self.paste = Some(Vec::new());
                }
            }
        }
        if !keys.is_empty() {
            events.push(serde_json::json!({"keys": String::from_utf8_lossy(&keys)}));
        }
        events
    }
}

mod navigation;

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
        serde_json::json!({"caps":["images","kitty"]})
    } else {
        serde_json::json!({})
    };
    let attached = match rpc.attach(socket, caps) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("ptyra: {e}");
            return ExitCode::FAILURE;
        }
    };
    let client = json_field(&attached, "id");
    rpc.view = Some((client.clone(), crate::json_field(&attached, "token")));
    let mut placed = String::new();
    let raw = RawTerm::enter();
    let (mut rows, mut cols) = window_size();
    // Keys and frames arrive on one channel, so the view waits on both and polls
    // neither (M36). A frame call holds until the frame differs from the last one.
    enum Input {
        Keys(serde_json::Value),
        Frame(Option<String>),
        Winch,
    }
    let (tx, rx) = mpsc::channel::<Input>();
    let keys_tx = tx.clone();
    thread::spawn(move || {
        let mut stdin = io::stdin();
        let mut buf = [0u8; 1024];
        let mut input = HostInput::default();
        loop {
            // Give a standalone Escape key a bounded wait for a paste prefix.
            if input.paste.is_none() && !input.pending.is_empty() {
                let mut fd = libc::pollfd {
                    fd: 0,
                    events: libc::POLLIN,
                    revents: 0,
                };
                if unsafe { libc::poll(&mut fd, 1, 50) } == 0 {
                    let keys = serde_json::json!({"keys": String::from_utf8_lossy(&input.pending)});
                    input.pending.clear();
                    if keys_tx.send(Input::Keys(keys)).is_err() {
                        return;
                    }
                }
            }
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    for event in input.push(&buf[..n]) {
                        if keys_tx.send(Input::Keys(event)).is_err() {
                            return;
                        }
                    }
                }
            }
        }
    });
    let winch_tx = tx.clone();
    let mut pipes = [0; 2];
    if unsafe { libc::pipe(pipes.as_mut_ptr()) } == 0 {
        let flags = unsafe { libc::fcntl(pipes[1], libc::F_GETFL) };
        unsafe { libc::fcntl(pipes[1], libc::F_SETFL, flags | libc::O_NONBLOCK) };
        WINCH_PIPE.store(pipes[1], Ordering::Relaxed);
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_winch as *const () as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(libc::SIGWINCH, &action, std::ptr::null_mut());
        }
        thread::spawn(move || {
            let mut buf = [0u8; 32];
            loop {
                let n = unsafe { libc::read(pipes[0], buf.as_mut_ptr().cast(), buf.len()) };
                if n <= 0 || winch_tx.send(Input::Winch).is_err() {
                    break;
                }
            }
        });
    }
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
    let _ = stdout.write_all(b"\x1b[?2004h\x1b[?25l\x1b[2J");
    let mut last = String::new();
    // The program's kitty keyboard flags, as last pushed to the host (M33).
    let mut mirrored = 0u8;
    let reserved = navigation::key(&env::var("PTYRA_VIEW_KEY").unwrap_or_default());
    let mut panel = navigation::Panel::default();
    let mut current = String::new();
    let mut shown = None;
    loop {
        let line = match rx.recv() {
            Ok(Input::Keys(params)) => {
                let was_open = panel.open;
                if panel
                    .input(&mut rpc, &client, &params, reserved, Live::layout(rows).0)
                    .is_err()
                {
                    restore_cursor(&mut stdout, mirrored);
                    drop(raw);
                    return ExitCode::SUCCESS;
                }
                if !panel.open && !was_open {
                    continue;
                }
                last.clear();
                current.clone()
            }
            Ok(Input::Winch) => {
                let (next_rows, next_cols) = window_size();
                if next_rows != rows || next_cols != cols {
                    rows = next_rows;
                    cols = next_cols;
                    push_size(socket, rows, cols);
                    last.clear();
                }
                if panel.open
                    && panel
                        .resize(&mut rpc, &client, Live::layout(rows).0)
                        .is_err()
                {
                    restore_cursor(&mut stdout, mirrored);
                    return ExitCode::SUCCESS;
                }
                current.clone()
            }
            Ok(Input::Frame(Some(line))) => {
                current.clone_from(&line);
                line
            }
            Ok(Input::Frame(None)) | Err(_) => {
                restore_cursor(&mut stdout, mirrored);
                drop(raw);
                return ExitCode::SUCCESS;
            }
        };
        let value: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        if let Some(pane) = value["result"]["text_pane"].as_str() {
            if shown.get_or_insert_with(|| pane.to_string()) != pane {
                restore_cursor(&mut stdout, mirrored);
                return ExitCode::SUCCESS;
            }
        }
        if let Some((text, paint, history, mut status)) = frame(&value) {
            let asks = value["result"]["asks"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if let Some(id) = &panel.answered {
                if asks.iter().any(|ask| ask["id"] == *id) {
                    continue;
                }
                panel.answered = None;
                if asks.is_empty() && panel.close(&mut rpc, &client).is_err() {
                    restore_cursor(&mut stdout, mirrored);
                    return ExitCode::SUCCESS;
                }
            }
            if panel.open {
                if mirrored != 0 {
                    let _ = stdout.write_all(host_kitty_flags(mirrored, 0).as_bytes());
                    mirrored = 0;
                }
                if kitty && !placed.is_empty() {
                    place_images(&mut stdout, &mut rpc, &client, &[]);
                    placed.clear();
                }
                let (height, slots) = Live::layout(rows);
                let (grid, history, status) = panel.render(asks, height, cols, slots);
                draw(&mut stdout, &grid, &[], &history, &status, rows, cols);
                continue;
            }
            if !asks.is_empty() {
                let hint = format!(" Ctrl-{} asks", char::from(reserved as u8 + 64));
                status = clip(&status, cols.saturating_sub(hint.len() as u16 + 1), false) + &hint;
            }
            let images = if kitty {
                shown_images(&line, Live::layout(rows).0)
            } else {
                Vec::new()
            };
            let listed = serde_json::to_string(&images).unwrap_or_default();
            let links = frame_links(&line);
            let grid_links: &[_] = if paint.is_empty() { &links } else { &[] };
            let grid = if paint.is_empty() {
                text.as_str()
            } else {
                paint.as_str()
            };
            let view = format!(
                "{text}\n{paint}\n{status}\n{}\n{links:?}",
                history.join("\n")
            );
            if view != last || listed != placed {
                draw(&mut stdout, grid, grid_links, &history, &status, rows, cols);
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

fn frame(value: &serde_json::Value) -> Option<(String, String, Vec<String>, String)> {
    let result = value.get("result")?;
    let text = result.get("text")?.as_str()?.to_string();
    let paint = result
        .get("paint")
        .and_then(|paint| paint.as_str())
        .unwrap_or("")
        .to_string();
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
    let status = if status.starts_with("ask ")
        && result["asks"]
            .as_array()
            .is_some_and(|asks| !asks.is_empty())
    {
        chrome
    } else if chrome.is_empty() {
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
    Some((text, paint, history, status))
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
    let _ = stdout.write_all(b"\x1b[?2004l\x1b[?25h");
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

fn ensure_server(socket: &Path, rows: u16, cols: u16, mut cmd: Command) {
    if UnixStream::connect(socket).is_ok() {
        return;
    }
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
    view: Option<(String, String)>,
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
            view: None,
            read,
        })
    }

    fn attach(&mut self, socket: &Path, mut params: serde_json::Value) -> io::Result<String> {
        let pid = fs::canonicalize(format!("{}.pid", socket.display()))?;
        params["secret"] = fs::read_to_string(pid.with_file_name("view.secret"))?.into();
        let reply = self.call("view.attach", &params.to_string())?;
        if json_field(&reply, "token").is_empty() {
            if json_field(&reply, "data") == "pane_origin" {
                return Err(io::Error::other(
                    "views cannot attach from inside a ptyra pane. Run this from another terminal",
                ));
            }
            return Err(io::Error::other("view rejected"));
        }
        Ok(reply)
    }

    fn call(&mut self, method: &str, params: &str) -> io::Result<String> {
        let authenticated;
        let params = if matches!(
            method,
            "view.input"
                | "view.answer"
                | "view.click"
                | "view.wheel"
                | "view.appearance"
                | "look.set"
                | "guard.set"
                | "extension.install"
                | "extension.uninstall"
                | "extension.enable"
                | "extension.disable"
                | "extension.reload"
        ) {
            let (client, token) = self
                .view
                .as_ref()
                .ok_or_else(|| io::Error::other("view not attached"))?;
            let mut value: serde_json::Value = serde_json::from_str(params)?;
            value["client"] = client.as_str().into();
            value["token"] = token.as_str().into();
            authenticated = value.to_string();
            &authenticated
        } else {
            params
        };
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
    target: PathBuf,
}

impl PidFile {
    fn create(socket: &Path, state: &Path) -> io::Result<Self> {
        // Keep the numeric PID readable and let later views locate custom state directories.
        let path = PathBuf::from(format!("{}.pid", socket.display()));
        let path = std::path::absolute(path)?;
        let path = path
            .parent()
            .unwrap()
            .canonicalize()?
            .join(path.file_name().unwrap());
        let target = state.canonicalize()?.join("ptyra.pid");
        let _ = fs::remove_file(&target);
        write!(fs::File::create_new(&target)?, "{}", std::process::id())?;
        if path != target {
            let _ = fs::remove_file(&path);
            std::os::unix::fs::symlink(&target, &path)?;
        }
        Ok(Self { path, target })
    }
}

impl Drop for PidFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_file(self.target.with_file_name("view.secret"));
        let _ = fs::remove_file(&self.target);
    }
}

fn grid_path(pid: &str) -> PathBuf {
    env::var_os("PTYRA_GRID_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(format!("ptyra-{pid}.grid.sock"))
}

fn control_path() -> PathBuf {
    match env::var("PTYRA_SOCKET") {
        Ok(path) if !path.is_empty() => PathBuf::from(path),
        _ => PathBuf::from(format!("/tmp/ptyra-{}.sock", std::process::id())),
    }
}

struct ControlSocket(PathBuf);

fn listen_error(path: &Path, error: io::Error) -> ExitCode {
    if error.kind() == io::ErrorKind::AddrInUse {
        eprintln!("ptyra: a server is already running at {}", path.display());
    } else {
        eprintln!("ptyra: could not listen on {}: {error}", path.display());
    }
    ExitCode::FAILURE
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

struct ExtProc {
    child: std::process::Child,
    write: Arc<Mutex<UnixStream>>,
    pending: Arc<Mutex<HashMap<u64, Sender<String>>>>,
    /// Set when the extension's end of fd 3 closes, which is how the loop learns of a crash.
    closed: Arc<AtomicBool>,
    started: Instant,
    backoff: Duration,
}

/// A process told to stop. It is not started again until it has exited.
struct Stopping {
    done: Arc<AtomicBool>,
    restart: bool,
}

const FIRST_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(60);

struct ExtHub {
    state: PathBuf,
    wake: Arc<Wake>,
    tx: Sender<ControlRequest>,
    running: HashMap<String, ExtProc>,
    stopping: HashMap<String, Stopping>,
    restart: HashMap<String, (Instant, Duration)>,
    next_call: u64,
}

impl ExtHub {
    fn new(state: PathBuf, wake: Arc<Wake>, tx: Sender<ControlRequest>) -> Self {
        Self {
            state,
            wake,
            tx,
            running: HashMap::new(),
            stopping: HashMap::new(),
            restart: HashMap::new(),
            next_call: 1,
        }
    }

    fn start(&mut self, name: &str, backoff: Duration, bus: &mut Bus) {
        self.restart.remove(name);
        if self.running.contains_key(name) {
            return;
        }
        if let Some(stopping) = self.stopping.get_mut(name) {
            stopping.restart = true;
            return;
        }
        match self.spawn(name, backoff) {
            Ok(proc) => {
                self.running.insert(name.to_string(), proc);
            }
            Err(error) => {
                ptyra::extensions::append_log(&self.state, name, format!("{error}\n").as_bytes());
                self.crashed(name, backoff, bus);
            }
        }
    }

    fn spawn(&self, name: &str, backoff: Duration) -> io::Result<ExtProc> {
        let dir = ptyra::extensions::installed_dir(&self.state, name);
        let manifest = ptyra::extensions::read_manifest(&dir).map_err(io::Error::other)?;
        if manifest.kind != "service" {
            return Err(io::Error::other("not a service extension"));
        }
        // The service must not inherit the server end or it never sees EOF on a crash.
        let (parent, child_socket) = UnixStream::pair()?;
        let write = Arc::new(Mutex::new(parent.try_clone()?));
        let child_fd = child_socket.as_raw_fd();
        let mut command = Command::new(&manifest.run[0]);
        command
            .args(&manifest.run[1..])
            .current_dir(&dir)
            .env("PTYRA_EXTENSION_FD", "3")
            .env_remove("PTYRA_STATE")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        unsafe {
            command.pre_exec(move || {
                if libc::dup2(child_fd, 3) < 0 || libc::fcntl(3, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                if child_fd != 3 {
                    libc::close(child_fd);
                }
                Ok(())
            });
        }
        let mut child = command.spawn()?;
        drop(child_socket);
        let pipes: [Option<Box<dyn Read + Send>>; 2] = [
            child.stdout.take().map(|pipe| Box::new(pipe) as _),
            child.stderr.take().map(|pipe| Box::new(pipe) as _),
        ];
        for pipe in pipes.into_iter().flatten() {
            let state = self.state.clone();
            let name = name.to_string();
            thread::spawn(move || log_pipe(pipe, state, name));
        }
        let pending = Arc::new(Mutex::new(HashMap::new()));
        let closed = Arc::new(AtomicBool::new(false));
        {
            let (tx, wake, write) = (self.tx.clone(), self.wake.clone(), write.clone());
            let (pending, closed) = (pending.clone(), closed.clone());
            let origin = CallOrigin {
                fd3: Some(name.to_string()),
                conn: NEXT_CONN.fetch_add(1, Ordering::Relaxed),
                closed: false,
            };
            thread::spawn(move || {
                handle_ext_conn(parent, tx, wake.clone(), origin, pending.clone(), write);
                // Callers still waiting get `Unavailable` now, not at their timeout.
                pending.lock().expect("pending").clear();
                closed.store(true, Ordering::Release);
                wake.wake();
            });
        }
        Ok(ExtProc {
            child,
            write,
            pending,
            closed,
            started: Instant::now(),
            backoff,
        })
    }

    fn stop(&mut self, name: &str) {
        self.restart.remove(name);
        if let Some(stopping) = self.stopping.get_mut(name) {
            stopping.restart = false;
        }
        if let Some(proc) = self.running.remove(name) {
            self.retire(name, proc.child);
        }
    }

    /// Waits for the exit on its own thread: a process may ignore SIGTERM for 2 s.
    fn retire(&mut self, name: &str, mut child: std::process::Child) {
        let done = Arc::new(AtomicBool::new(false));
        self.stopping.insert(
            name.to_string(),
            Stopping {
                done: Arc::clone(&done),
                restart: false,
            },
        );
        unsafe {
            libc::kill(child.id() as i32, libc::SIGTERM);
        }
        let wake = Arc::clone(&self.wake);
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline && matches!(child.try_wait(), Ok(None)) {
                thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
            done.store(true, Ordering::Release);
            wake.wake();
        });
    }

    fn stop_all(&mut self) {
        let names: Vec<String> = self.running.keys().cloned().collect();
        for name in names {
            self.stop(&name);
        }
        let deadline = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < deadline
            && !self
                .stopping
                .values()
                .all(|stopping| stopping.done.load(Ordering::Acquire))
        {
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn crashed(&mut self, name: &str, backoff: Duration, bus: &mut Bus) {
        bus.extension_disconnected(name);
        if bus.extension_enabled(name) {
            self.restart
                .insert(name.to_string(), (Instant::now() + backoff, backoff));
        }
    }

    /// Returns whether an extension started, stopped, or crashed.
    fn tick(&mut self, bus: &mut Bus) -> bool {
        let stopped: Vec<String> = self
            .stopping
            .iter()
            .filter(|(_, stopping)| stopping.done.load(Ordering::Acquire))
            .map(|(name, _)| name.clone())
            .collect();
        let closed: Vec<String> = self
            .running
            .iter()
            .filter(|(_, proc)| proc.closed.load(Ordering::Acquire))
            .map(|(name, _)| name.clone())
            .collect();
        let due: Vec<String> = self
            .restart
            .iter()
            .filter(|(_, (at, _))| Instant::now() >= *at)
            .map(|(name, _)| name.clone())
            .collect();
        let changed = !(stopped.is_empty() && closed.is_empty() && due.is_empty());
        for name in stopped {
            if self.stopping.remove(&name).is_some_and(|s| s.restart) {
                self.start(&name, FIRST_BACKOFF, bus);
            }
        }
        for name in closed {
            if let Some(proc) = self.running.remove(&name) {
                // One that ran for a while starts over at the first delay.
                let backoff = if proc.started.elapsed() >= MAX_BACKOFF {
                    FIRST_BACKOFF
                } else {
                    proc.backoff
                };
                self.retire(&name, proc.child);
                self.crashed(&name, backoff, bus);
            }
        }
        for name in due {
            let Some((_, backoff)) = self.restart.remove(&name) else {
                continue;
            };
            if bus.extension_enabled(&name) {
                bus.set_ext_state(&name, "starting");
                self.start(&name, (backoff * 2).min(MAX_BACKOFF), bus);
            }
        }
        changed
    }

    /// When the next crashed extension is due to start again.
    fn next_due(&self) -> Option<Duration> {
        self.restart
            .values()
            .map(|(at, _)| at.saturating_duration_since(Instant::now()))
            .min()
    }

    fn forward_shared(hub: &Arc<Mutex<Self>>, call: &ptyra::ExtCall) -> String {
        let value = &call.request;
        let id = value.get("id").cloned().unwrap_or(serde_json::Value::Null);
        let method = value.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = value
            .get("params")
            .cloned()
            .unwrap_or(serde_json::json!({}));
        let (pending, write, call_id) = {
            let mut hub = hub.lock().expect("extensions");
            let call_id = hub.next_call;
            hub.next_call += 1;
            let Some(proc) = hub.running.get_mut(&call.owner) else {
                return ptyra_unavailable(&id);
            };
            (Arc::clone(&proc.pending), Arc::clone(&proc.write), call_id)
        };
        let (tx, rx) = mpsc::channel();
        pending.lock().expect("pending").insert(call_id, tx);
        let message = serde_json::json!({"extension_call":{"id": call_id, "method": method, "params": params}});
        // Calls and replies share fd 3. Keep each JSON line intact without
        // holding the hub lock while the extension processes a request.
        let sent = writeln!(write.lock().expect("extension writer"), "{message}");
        if sent.is_err() {
            pending.lock().expect("pending").remove(&call_id);
            return ptyra_unavailable(&id);
        }
        match rx.recv_timeout(call.timeout) {
            Ok(reply) => {
                let reply: serde_json::Value =
                    serde_json::from_str(&reply).unwrap_or(serde_json::Value::Null);
                if let Some(result) = reply.pointer("/extension_reply/result") {
                    serde_json::json!({"jsonrpc":"2.0","id": id, "result": result}).to_string()
                } else {
                    let message = reply
                        .pointer("/extension_reply/error")
                        .and_then(|error| error.as_str())
                        .unwrap_or("Unavailable");
                    serde_json::json!({"jsonrpc":"2.0","id": id, "error":{"code":-32000,"message": message}}).to_string()
                }
            }
            Err(_) => {
                pending.lock().expect("pending").remove(&call_id);
                ptyra_unavailable(&id)
            }
        }
    }
}

fn ptyra_unavailable(id: &serde_json::Value) -> String {
    serde_json::json!({"jsonrpc":"2.0","id": id, "error":{"code":-32000,"message":"Unavailable"}})
        .to_string()
}

fn log_pipe(mut pipe: impl Read, state: PathBuf, name: String) {
    let mut buf = [0u8; 1024];
    loop {
        match pipe.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => ptyra::extensions::append_log(&state, &name, &buf[..n]),
        }
    }
}

fn handle_ext_conn(
    conn: UnixStream,
    tx: Sender<ControlRequest>,
    wake: Arc<Wake>,
    origin: CallOrigin,
    pending: Arc<Mutex<HashMap<u64, Sender<String>>>>,
    write: Arc<Mutex<UnixStream>>,
) {
    let mut lines = BufReader::new(conn);
    let mut line = String::new();
    loop {
        line.clear();
        match lines.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                let value: serde_json::Value =
                    serde_json::from_str(line.trim()).unwrap_or(serde_json::Value::Null);
                if let Some(reply) = value.get("extension_reply") {
                    if let Some(id) = reply.get("id").and_then(|id| id.as_u64()) {
                        if let Some(waiter) = pending.lock().expect("pending").remove(&id) {
                            let _ = waiter.send(line.trim().to_string());
                        }
                    }
                    continue;
                }
                let (reply_tx, reply_rx) = mpsc::channel();
                if tx
                    .send((line.trim_end().to_string(), reply_tx, None, origin.clone()))
                    .is_err()
                {
                    return;
                }
                wake.wake();
                let Ok(response) = reply_rx.recv_timeout(Duration::from_secs(65)) else {
                    return;
                };
                if writeln!(write.lock().expect("extension writer"), "{response}").is_err() {
                    return;
                }
            }
        }
    }
}

fn extension_cli(args: Vec<String>) -> ExitCode {
    let mut args = args.into_iter();
    let Some(cmd) = args.next() else {
        eprintln!("usage: ptyra extension list|install|uninstall|enable|disable|reload|run");
        return ExitCode::from(2);
    };
    if cmd == "list" {
        return match rpc_plain("extension.list", "{}") {
            Ok(reply) => {
                println!("{reply}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    if cmd == "run" {
        let Some(name) = args.next() else {
            eprintln!("usage: ptyra extension run <name>");
            return ExitCode::from(2);
        };
        let extra: Vec<String> = args.filter(|arg| arg != "--").collect();
        return extension_run(&name, &extra);
    }
    let from = if cmd == "install" && args.clone().next().as_deref() == Some("--from") {
        let _ = args.next();
        let Some(path) = args.next() else {
            eprintln!("usage: ptyra extension install --from <directory>");
            return ExitCode::from(2);
        };
        match fs::canonicalize(path) {
            Ok(path) => Some(path),
            Err(error) => {
                eprintln!("ptyra: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    // Built here, so the output is visible and a long build cannot time the call out.
    let name = if let Some(from) = &from {
        match ptyra::extensions::build(from) {
            Ok(manifest) => manifest.name,
            Err(error) => {
                eprintln!("ptyra: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        args.next().unwrap_or_default()
    };
    if name.is_empty() {
        eprintln!("usage: ptyra extension {cmd} <name>");
        return ExitCode::from(2);
    }
    let method = format!("extension.{cmd}");
    let mut params = serde_json::json!({"name": name});
    if let Some(from) = from {
        params["from"] = serde_json::json!(from);
    }
    match rpc_view(&method, &params.to_string()) {
        Ok(reply) if reply.contains("\"error\"") => {
            eprintln!("{reply}");
            ExitCode::FAILURE
        }
        Ok(reply) => {
            println!("{reply}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn extension_run(name: &str, extra: &[String]) -> ExitCode {
    if !ptyra::extensions::valid_name(name) {
        eprintln!("ptyra: invalid extension name");
        return ExitCode::FAILURE;
    }
    let socket = control_path_cli();
    let state = fs::canonicalize(format!("{}.pid", socket.display()))
        .ok()
        .and_then(|pid| pid.parent().map(Path::to_owned))
        .unwrap_or_else(durable::dir);
    let dir = ptyra::extensions::installed_dir(&state, name);
    let Ok(manifest) = ptyra::extensions::read_manifest(&dir) else {
        eprintln!(
            "ptyra: the {name} extension is not installed. Run `ptyra extension install {name}`."
        );
        return ExitCode::FAILURE;
    };
    if manifest.kind != "view" {
        eprintln!("ptyra: {name} is a service extension and is started by the server");
        return ExitCode::FAILURE;
    }
    if extension_disabled(name) {
        eprintln!("ptyra: {name} is disabled");
        return ExitCode::FAILURE;
    }
    let mut command = Command::new(dir.join(&manifest.run[0]));
    // The desktop app's server keeps its grid socket beside the control socket.
    let grid = fs::read_to_string(format!("{}.pid", socket.display()))
        .ok()
        .and_then(|pid| {
            Some(
                socket
                    .parent()?
                    .join(format!("ptyra-{}.grid.sock", pid.trim())),
            )
        })
        .filter(|path| path.exists());
    if let (None, Some(dir)) = (
        env::var_os("PTYRA_GRID_DIR"),
        grid.as_deref().and_then(Path::parent),
    ) {
        command.env("PTYRA_GRID_DIR", dir);
    }
    let error = command
        .args(&manifest.run[1..])
        .args(extra)
        .env("PTYRA_SOCKET", socket)
        .current_dir(&dir)
        .exec();
    eprintln!("ptyra: {error}");
    ExitCode::FAILURE
}

fn extension_disabled(name: &str) -> bool {
    let Ok(reply) = rpc_plain("extension.list", "{}") else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&reply) else {
        return false;
    };
    value["result"]["extensions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|row| {
            row.get("name").and_then(|item| item.as_str()) == Some(name)
                && row.get("installed").and_then(|item| item.as_bool()) == Some(true)
                && row.get("enabled").and_then(|item| item.as_bool()) == Some(false)
        })
}

fn rpc_plain(method: &str, params: &str) -> io::Result<String> {
    let socket = control_path_cli();
    let mut rpc = Rpc::connect(&socket)?;
    rpc.call(method, params)
}

fn rpc_view(method: &str, params: &str) -> io::Result<String> {
    let socket = control_path_cli();
    let mut rpc = Rpc::connect(&socket)?;
    let attached = rpc.attach(&socket, serde_json::json!({}))?;
    rpc.view = Some((json_field(&attached, "id"), json_field(&attached, "token")));
    rpc.call(method, params)
}

fn control_path_cli() -> PathBuf {
    if let Ok(path) = env::var("PTYRA_SOCKET") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    ptyra::desktop_runtime_dir().join("ptyra.sock")
}

mod peer;

#[derive(Clone, Default)]
struct CallOrigin {
    fd3: Option<String>,
    conn: u64,
    /// Not a call: the connection ended.
    closed: bool,
}

/// Tells the loop that a connection ended, however its thread returns.
struct Hangup(Sender<ControlRequest>, Arc<Wake>, u64);

impl Drop for Hangup {
    fn drop(&mut self) {
        let origin = CallOrigin {
            fd3: None,
            conn: self.2,
            closed: true,
        };
        let _ = self
            .0
            .send((String::new(), mpsc::channel().0, None, origin));
        self.1.wake();
    }
}

type ControlRequest = (String, Sender<String>, Option<peer::Peer>, CallOrigin);

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

fn accept_control(
    listener: UnixListener,
    tx: Sender<ControlRequest>,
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
    tx: Sender<ControlRequest>,
    account: Option<String>,
    wake: Arc<Wake>,
) {
    let mut write = match conn.try_clone() {
        Ok(write) => write,
        Err(_) => return,
    };
    let peer = peer::peer(&conn);
    let origin = CallOrigin {
        fd3: None,
        conn: NEXT_CONN.fetch_add(1, Ordering::Relaxed),
        closed: false,
    };
    let _hangup = Hangup(tx.clone(), Arc::clone(&wake), origin.conn);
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
                if tx
                    .send((line.trim_end().to_string(), reply_tx, peer, origin.clone()))
                    .is_err()
                {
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

impl Drop for ControlSocket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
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

enum HistoryTone {
    Failed,
    Running,
    Ok,
    Dim,
}

fn history_tone(line: &str) -> HistoryTone {
    if line.contains("  failed ") {
        HistoryTone::Failed
    } else if line.contains("  running") {
        HistoryTone::Running
    } else if line.contains("  exit 0") || line.contains("  done") {
        HistoryTone::Ok
    } else {
        HistoryTone::Dim
    }
}

fn history_sgr(line: &str) -> &'static str {
    match history_tone(line) {
        HistoryTone::Failed => "31",
        HistoryTone::Running => "36",
        HistoryTone::Ok => "32",
        HistoryTone::Dim => "2",
    }
}

fn status_sgr(status: &str) -> &'static str {
    if status.starts_with("ask ") || status.contains(" ask ") {
        "97;45"
    } else if status.contains("[echo off:") {
        "30;43"
    } else if status.contains("exit ") && !status.contains("exit 0") {
        "97;41"
    } else if status.starts_with("running") {
        "30;46"
    } else if status.starts_with("edit") {
        "30;42"
    } else {
        "97;44"
    }
}

fn clip(mut text: &str, cols: u16, paint: bool) -> String {
    use unicode_width::UnicodeWidthChar;
    let mut left = usize::from(cols);
    let mut out = String::new();
    let mut linked = false;
    while !text.is_empty() {
        if paint {
            if let Some((url, rest)) = text
                .strip_prefix("\x1b]8;;")
                .and_then(|s| s.split_once("\x1b\\"))
            {
                if !url.contains(char::is_control) {
                    out.push_str(&text[..text.len() - rest.len()]);
                    linked = !url.is_empty();
                }
                text = rest;
                continue;
            }
        }
        if paint && text.starts_with("\x1b[") {
            let end = text[2..]
                .bytes()
                .take_while(|b| b.is_ascii_digit() || *b == b';' || *b == b':')
                .count()
                + 2;
            if text.as_bytes().get(end) == Some(&b'm') {
                out.push_str(&text[..=end]);
                text = &text[end + 1..];
                continue;
            }
        }
        let ch = text.chars().next().unwrap();
        text = &text[ch.len_utf8()..];
        let Some(width) = ch.width() else { continue };
        if width > left {
            break;
        }
        left -= width;
        out.push(ch);
    }
    if linked {
        out.push_str("\x1b]8;;\x1b\\");
    }
    out
}

fn draw(
    stdout: &mut impl Write,
    text: &str,
    links: &[(usize, usize, usize, String)],
    history: &[String],
    status: &str,
    rows: u16,
    cols: u16,
) {
    let (grid_rows, history_rows) = Live::layout(rows);
    let mut out = String::from("\x1b[H");
    for (index, line) in text.split('\n').take(usize::from(grid_rows)).enumerate() {
        let row = index + 1;
        let line = clip(line, cols, true);
        let line = if links.is_empty() {
            line
        } else {
            linked(&line, index, links)
        };
        out.push_str(&format!("\x1b[{row};1H\x1b[K{line}\x1b[0m"));
        if !links.is_empty() {
            out.push_str("\x1b]8;;\x1b\\");
        }
    }
    let history = &history[history.len().saturating_sub(usize::from(history_rows))..];
    for slot in 0..usize::from(history_rows) {
        let line = history.get(slot).map(String::as_str).unwrap_or("");
        let row = grid_rows + 1 + u16::try_from(slot).unwrap_or(0);
        let sgr = history_sgr(line);
        let line = clip(line, cols, false);
        out.push_str(&format!("\x1b[{row};1H\x1b[K\x1b[{sgr}m{line}\x1b[0m"));
    }
    if rows > 1 {
        let sgr = status_sgr(status);
        let status = clip(status, cols.saturating_sub(1), false);
        out.push_str(&format!("\x1b[{rows};1H\x1b[{sgr}m{status}\x1b[K\x1b[0m"));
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
    if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut size) } == -1
        || size.ws_row == 0
        || size.ws_col == 0
    {
        return (24, 80);
    }
    (size.ws_row, size.ws_col)
}

/// The host window changed. A one-shot grid client asks for the new size, then
/// leaves. The earliest grid client still attached is the size owner, so a native
/// window that connected first keeps the size and this write changes nothing.
fn push_size(control: &Path, rows: u16, cols: u16) {
    let (rows, _) = Live::layout(rows);
    if rows == 0 || cols == 0 {
        return;
    }
    let Ok(pid) = fs::read_to_string(format!("{}.pid", control.display())) else {
        return;
    };
    let path = grid_path(pid.trim());
    let Ok(mut stream) = UnixStream::connect(&path) else {
        return;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
    let hello = match env::var("PTYRA_ACCOUNT") {
        Ok(account) if !account.is_empty() => format!(
            r#"{{"proto":1,"caps":[],"principal":{}}}"#,
            serde_json::to_string(&account).unwrap_or_else(|_| "\"\"".to_string())
        ),
        _ => r#"{"proto":1,"caps":[]}"#.to_string(),
    };
    if writeln!(stream, "{hello}").is_err() {
        return;
    }
    let mut welcome = String::new();
    let Ok(cloned) = stream.try_clone() else {
        return;
    };
    if BufReader::new(cloned).read_line(&mut welcome).is_err() {
        return;
    }
    let _ = writeln!(stream, r#"{{"resize":{{"rows":{rows},"cols":{cols}}}}}"#);
    let _ = stream.flush();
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

#[cfg(test)]
mod color_tests {
    use super::{history_tone, status_sgr, HistoryTone};
    #[test]
    fn paste_boundaries_span_reads() {
        let mut input = super::HostInput::default();
        assert_eq!(input.push(b"a\x1b[20")[0]["keys"], "a");
        assert!(input.push(b"0~echo\nhi\x1b[2").is_empty());
        let events = input.push(b"01~b");
        assert_eq!(events[0]["paste"], "echo\nhi");
        assert_eq!(events[1]["keys"], "b");
    }

    #[test]
    fn asks_across_panes_appear_once() {
        let result = r#"{"result":{"text":"","status":"ask First","asks":[{"prompt":"First"},{"prompt":"Second"}]}}"#;
        assert_eq!(
            super::frame(&serde_json::from_str(result).unwrap())
                .unwrap()
                .3,
            "ask First  ask Second"
        );
    }

    #[test]
    fn newest_history_and_cell_limits() {
        assert_eq!(super::clip("\x1b[32m界界", 3, true), "\x1b[32m界");
        let mut out = Vec::new();
        super::draw(
            &mut out,
            "",
            &[],
            &["old".into(), "two".into(), "three".into(), "four!".into()],
            "a界界",
            6,
            4,
        );
        let text = String::from_utf8(out).unwrap();
        assert!(
            !text.contains("old")
                && text.contains("two")
                && text.contains("four")
                && !text.contains('!')
        );
        assert!(text.contains("a界") && !text.contains("界界"));
    }

    #[test]
    fn history_and_status_colors_follow_the_outcome() {
        assert!(matches!(
            history_tone("7  ls  failed 2  4ms    "),
            HistoryTone::Failed
        ));
        assert!(matches!(
            history_tone("7  ls  exit 0  4ms    "),
            HistoryTone::Ok
        ));
        assert!(matches!(
            history_tone("7  ls  done  4ms    "),
            HistoryTone::Ok
        ));
        assert!(matches!(
            history_tone("7  ls  running  -    "),
            HistoryTone::Running
        ));
        assert!(matches!(
            history_tone("7  ls  edit  -    "),
            HistoryTone::Dim
        ));
        assert_eq!(status_sgr("ask Ship it?"), "97;45");
        assert_eq!(status_sgr("edit  ask Ship it?"), "97;45");
        assert_eq!(status_sgr("edit  [echo off: input not logged]"), "30;43");
        assert_eq!(status_sgr("done exit 2"), "97;41");
        assert_eq!(status_sgr("edit  exit 2"), "97;41");
        assert_eq!(status_sgr("edit  exit 0"), "30;42");
        assert_eq!(status_sgr("running ls"), "30;46");
        assert_eq!(status_sgr("raw"), "97;44");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_an_event_poll_with_a_cursor_is_a_read() {
        let poll = |line| super::is_event_poll(line);
        assert!(poll(
            r#"{"method":"events.subscribe","params":{"filter":"notifications","since":0}}"#
        ));
        assert!(!poll(
            r#"{"method":"events.subscribe","params":{"filter":"notifications"}}"#
        ));
        assert!(!poll(
            r#"{"method":"block.run","params":{"command":"events.subscribe","since":1}}"#
        ));
        assert!(!poll("not json"));
    }
}
