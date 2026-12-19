//! Bench mode for `scripts/desk-bench.sh`. Inert unless `PTYRA_DESK_BENCH=1`.
//!
//! Starts a private server on a short `/tmp` location, never the user's
//! per-user sockets. The webview times keys and CellCanvas draws, then
//! `bench_done` prints two lines and exits.

use desk_core::Location;
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, Runtime};

const COLS: usize = 200;
const ROWS: usize = 60;

pub fn enabled() -> bool {
    env::var("PTYRA_DESK_BENCH").ok().as_deref() == Some("1")
}

pub struct BenchHome {
    pub loc: Location,
    dir: PathBuf,
    keep: AtomicBool,
}

impl BenchHome {
    pub fn prepare() -> Result<Self, String> {
        let dir = PathBuf::from(format!("/tmp/pdb{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).map_err(|e| format!("bench dir: {e}"))?;
        let loc = Location {
            control: dir.join("c"),
            grid_dir: dir.clone(),
            state: dir.clone(),
        };
        check_len(&loc.control)?;
        check_len(&dir.join("ptyra-2147483647.grid.sock"))?;
        Ok(Self {
            loc,
            dir,
            keep: AtomicBool::new(false),
        })
    }

    pub fn panels_path(&self) -> PathBuf {
        self.dir.join("panels.json")
    }

    pub fn cleanup(&self) {
        stop_server(&self.loc);
        if !self.keep.load(Ordering::SeqCst) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    /// Stops the server but keeps its logs for a failed run.
    pub fn stop_keep(&self) {
        self.keep.store(true, Ordering::SeqCst);
        stop_server(&self.loc);
    }
}

fn check_len(path: &Path) -> Result<(), String> {
    let limit = if cfg!(target_os = "macos") { 104 } else { 108 };
    if path.as_os_str().len() >= limit {
        return Err(format!(
            "bench socket path too long (maximum {} bytes): {}",
            limit - 1,
            path.display()
        ));
    }
    Ok(())
}

fn pid_file(loc: &Location) -> PathBuf {
    PathBuf::from(format!("{}.pid", loc.control.display()))
}

fn read_pid(loc: &Location) -> Option<i32> {
    let text = fs::read_to_string(pid_file(loc)).ok()?;
    text.trim().parse().ok()
}

fn pid_alive(pid: i32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn stop_server(loc: &Location) {
    let Some(pid) = read_pid(loc) else {
        return;
    };
    let _ = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && pid_alive(pid) {
        thread::sleep(Duration::from_millis(50));
    }
    if pid_alive(pid) {
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
    }
}

fn cleanup_managed<R: Runtime>(app: &AppHandle<R>) {
    if let Some(home) = app.try_state::<BenchHome>() {
        home.cleanup();
    }
}

fn bench_cell(frame: u32, row: usize, col: usize) -> Value {
    let n = frame.wrapping_mul(7).wrapping_add((row * 13 + col) as u32);
    let ch = if frame.is_multiple_of(2) { "A" } else { "B" };
    let bg = if n.is_multiple_of(11) {
        json!({ "kind": "indexed", "index": n % 256 })
    } else {
        json!({ "kind": "default" })
    };
    json!({
        "text": ch,
        "width": 1,
        "fg": {
            "kind": "rgb",
            "r": n.wrapping_mul(37) & 255,
            "g": n.wrapping_mul(91) & 255,
            "b": n.wrapping_mul(53) & 255
        },
        "bg": bg,
        "attrs": { "bold": n.is_multiple_of(5) },
        "underline": { "style": "none", "color": { "kind": "default" } }
    })
}

fn bench_screen(frame: u32) -> Value {
    let mut rows = Vec::with_capacity(ROWS);
    for row in 0..ROWS {
        let mut cells = Vec::with_capacity(COLS);
        for col in 0..COLS {
            cells.push(bench_cell(frame, row, col));
        }
        rows.push(cells);
    }
    json!({
        "pane": "bench",
        "seq": frame,
        "buffer": "primary",
        "rows": rows,
        "palette": [],
        "cursor": { "row": 10, "col": 10, "visible": true }
    })
}

#[tauri::command]
pub fn bench_mode() -> bool {
    enabled()
}

#[tauri::command]
pub fn bench_push(frame: u32, app: AppHandle) -> Result<(), String> {
    if !enabled() {
        return Err("bench mode is off".into());
    }
    app.emit("ptyra://update", json!({ "screen": bench_screen(frame) }))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn bench_done(
    keys_p50: f64,
    keys_p99: f64,
    repaint_p50: f64,
    repaint_p99: f64,
    app: AppHandle,
) -> Result<(), String> {
    if !enabled() {
        return Err("bench mode is off".into());
    }
    println!("keys p50 {keys_p50:.2} p99 {keys_p99:.2}");
    println!("repaint p50 {repaint_p50:.2} p99 {repaint_p99:.2}");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    cleanup_managed(&app);
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub fn bench_fail(message: String, app: AppHandle) -> Result<(), String> {
    if !enabled() {
        return Err("bench mode is off".into());
    }
    eprintln!("desk-bench: {message}");
    if let Some(home) = app.try_state::<BenchHome>() {
        home.stop_keep();
        eprintln!("desk-bench: server logs kept in {}", home.dir.display());
    }
    app.exit(1);
    Ok(())
}

pub fn on_exit<R: Runtime>(app: &AppHandle<R>) {
    if enabled() {
        cleanup_managed(app);
    }
}
