//! Quitting asks the UI what happens to the server (M64). Where this process cannot stop the
//! server (Windows, inside WSL2), closing the window quits as before.

use super::{bench, AppState};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, State};

static ASKED: AtomicBool = AtomicBool::new(false);

/// Whether closing the window asks first.
pub(super) fn asks() -> bool {
    cfg!(unix) && !bench::enabled()
}

/// Asks the UI. A second request before its answer quits and leaves the server running, so a
/// UI that cannot answer never traps the user.
pub(super) fn ask(app: &AppHandle) {
    if !asks() || ASKED.swap(true, Ordering::AcqRel) || app.emit("ptyra://quit", ()).is_err() {
        app.exit(0);
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// `stop` true stops the server and quits, false only quits, and none stays.
#[tauri::command]
pub async fn quit(
    app: AppHandle,
    state: State<'_, AppState>,
    stop: Option<bool>,
) -> Result<(), String> {
    let Some(stop) = stop else {
        ASKED.store(false, Ordering::Release);
        return Ok(());
    };
    if stop {
        let _guard = state
            .updates
            .pending
            .try_lock()
            .map_err(|_| "Update in progress")?;
        super::update::stop_server(&state)?;
    }
    app.exit(0);
    Ok(())
}
