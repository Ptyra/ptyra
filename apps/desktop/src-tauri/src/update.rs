use super::{bench, AppState};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::{
    ipc::Channel,
    utils::{config::BundleType, platform::bundle_type},
    AppHandle, State,
};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Default)]
pub(super) struct Updates {
    pub pending: tauri::async_runtime::Mutex<Option<Update>>,
    stopping: AtomicBool,
}

impl Updates {
    pub fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Acquire)
    }
}

fn can_install(bundle: Option<BundleType>, executable: &Path) -> bool {
    match bundle {
        // Tauri also reports App for an unbundled macOS development binary.
        Some(BundleType::App) => executable.parent().is_some_and(|dir| {
            dir.ends_with("Contents/MacOS")
                && dir
                    .ancestors()
                    .nth(2)
                    .and_then(Path::extension)
                    .is_some_and(|ext| ext == "app")
        }),
        Some(BundleType::AppImage) => true,
        _ => false,
    }
}

fn self_install(_app: &AppHandle) -> bool {
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager;
        if _app.env().appimage.is_none_or(|path| path.is_empty()) {
            return false;
        }
    }
    tauri::utils::platform::current_exe().is_ok_and(|exe| can_install(bundle_type(), &exe))
}

fn preference(state: &AppState) -> Result<PathBuf, String> {
    Ok(state
        .panels_path
        .lock()
        .map_err(|e| e.to_string())?
        .with_file_name("auto-check.json"))
}

fn read(path: &Path) -> std::io::Result<bool> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
    }
}

fn write(path: &Path, enabled: bool) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, enabled.to_string())?;
    fs::rename(tmp, path)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    app: String,
    server: Option<String>,
    auto_check: bool,
    can_install: bool,
    can_restart: bool,
}

#[tauri::command]
pub fn update_status(app: AppHandle, state: State<AppState>) -> Result<Status, String> {
    Ok(Status {
        app: app.package_info().version.to_string(),
        server: state
            .with_any(|s| Ok(s.server_version.clone()))
            .ok()
            .flatten(),
        auto_check: !bench::enabled() && read(&preference(&state)?).map_err(|e| e.to_string())?,
        can_install: self_install(&app),
        can_restart: cfg!(unix),
    })
}

#[tauri::command]
pub fn set_auto_check(enabled: bool, state: State<AppState>) -> Result<(), String> {
    write(&preference(&state)?, enabled).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct Release {
    version: String,
    notes: String,
}

#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<Release>, String> {
    if bench::enabled() {
        return Ok(None);
    }
    let mut pending = state
        .updates
        .pending
        .try_lock()
        .map_err(|_| "Update in progress")?;
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    *pending = updater.check().await.map_err(|e| e.to_string())?;
    if let Some(update) = pending.as_mut() {
        // The check's limit would also cover the whole download, too short on a slow line.
        update.timeout = Some(Duration::from_secs(1800));
    }
    Ok(pending.as_ref().map(|u| Release {
        version: u.version.clone(),
        notes: format!("https://github.com/Ptyra/ptyra/releases/tag/v{}", u.version),
    }))
}

/// Stops the server and keeps this app from starting another.
pub(super) fn stop_server(state: &AppState) -> Result<(), String> {
    #[cfg(unix)]
    {
        state.updates.stopping.store(true, Ordering::Release);
        use std::io::ErrorKind::{ConnectionRefused, NotFound};
        // An update must also install when the server is already down.
        let stopped = desk_core::stop_server(&state.loc);
        if let Err(e) = stopped.or_else(|e| match e.kind() {
            NotFound | ConnectionRefused => Ok(()),
            _ => Err(e),
        }) {
            state.updates.stopping.store(false, Ordering::Release);
            return Err(format!("Could not stop the server: {e}"));
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        let _ = state;
        Err("Server restart unavailable on Windows".into())
    }
}

fn restart(app: AppHandle, state: &AppState) -> Result<(), String> {
    stop_server(state)?;
    app.restart()
}

#[tauri::command]
pub async fn restart_server(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let _guard = state
        .updates
        .pending
        .try_lock()
        .map_err(|_| "Update in progress")?;
    restart(app, &state)
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, AppState>,
    version: String,
    progress: Channel<String>,
) -> Result<(), String> {
    if !self_install(&app) {
        return Err("Use the release page to download this version".into());
    }
    let pending = state
        .updates
        .pending
        .try_lock()
        .map_err(|_| "Update in progress")?;
    let update = pending
        .as_ref()
        .filter(|u| u.version == version)
        .ok_or("Check for updates again")?;
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| {
        format!(
            "Download or signature verification failed: {e}. The app and shells are still running."
        )
    })?;
    let _ = progress.send("Installing...".into());
    update
        .install(bytes)
        .map_err(|e| format!("Installation failed: {e}. The app and shells are still running."))?;
    restart(app, &state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_app_and_appimage_install() {
        let exe = Path::new("/Applications/ptyra.app/Contents/MacOS/ptyra-desktop");
        assert!(can_install(Some(BundleType::App), exe));
        assert!(!can_install(
            Some(BundleType::App),
            Path::new("target/debug/ptyra-desktop")
        ));
        assert!(can_install(
            Some(BundleType::AppImage),
            Path::new("/usr/bin/ptyra-desktop")
        ));
        for bundle in [None, Some(BundleType::Deb), Some(BundleType::Msi)] {
            assert!(!can_install(bundle, exe));
        }
    }

    #[test]
    fn preference_defaults_on_and_round_trips() {
        let path = std::env::temp_dir().join(format!("ptyra-check-{}.json", std::process::id()));
        assert!(read(&path).unwrap());
        for enabled in [false, true] {
            write(&path, enabled).unwrap();
            assert_eq!(read(&path).unwrap(), enabled);
        }
        fs::remove_file(path).unwrap();
    }
}
