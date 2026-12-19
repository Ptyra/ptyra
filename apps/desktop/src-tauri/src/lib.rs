mod bench;

use desk_core::{find_or_start, location, Block, Location, Session, Start, Status, Update};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};

/// Secure event input is on only while the window is active and the shown pane has echo off.
pub fn secure_input_wanted(active: bool, secret: bool) -> bool {
    active && secret
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Panels {
    pub navigator: bool,
    pub history: bool,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            navigator: true,
            history: true,
        }
    }
}

struct Secure {
    active: bool,
    secret: bool,
    on: bool,
}

struct Inner {
    session: Option<Session>,
    refused: bool,
}

pub struct AppState {
    loc: Location,
    ptyra: PathBuf,
    panels_path: Mutex<PathBuf>,
    inner: Mutex<Inner>,
    secure: Mutex<Secure>,
    latest: Mutex<Update>,
}

fn merge_update(dst: &mut Update, src: Update) {
    if src.screen.is_some() {
        dst.screen = src.screen;
    }
    if let (Some(screen), Some(delta)) = (&mut dst.screen, src.screen_rows) {
        delta.apply(screen);
    }
    if src.tree.is_some() {
        dst.tree = src.tree;
    }
    if src.asks.is_some() {
        dst.asks = src.asks;
    }
    if src.blocks.is_some() {
        dst.blocks = src.blocks;
    }
    if src.agents.is_some() {
        dst.agents = src.agents;
    }
    if src.status.is_some() {
        dst.status = src.status;
        dst.editor = src.editor;
    } else if src.editor.is_some() {
        dst.editor = src.editor;
    }
    if src.shown.is_some() {
        dst.shown = src.shown;
    }
    if src.secret.is_some() {
        dst.secret = src.secret;
    }
}

impl AppState {
    fn with_session<T>(&self, f: impl FnOnce(&Session) -> Result<T, String>) -> Result<T, String> {
        let inner = self.inner.lock().map_err(|e| e.to_string())?;
        let session = inner
            .session
            .as_ref()
            .ok_or_else(|| "no session".to_string())?;
        f(session)
    }
}

pub fn locate_ptyra() -> PathBuf {
    let mut candidates = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("ptyra"));
            candidates.push(dir.join(concat!("ptyra-", env!("PTYRA_TARGET"))));
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest.join("../../../target/debug/ptyra"));
    candidates.push(manifest.join("../../../target/release/ptyra"));
    candidates.push(manifest.join(concat!("binaries/ptyra-", env!("PTYRA_TARGET"))));
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| manifest.join("../../../target/debug/ptyra"))
}

fn emit_update(app: &AppHandle, update: Update) {
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut latest) = state.latest.lock() {
            merge_update(&mut latest, update.clone());
        }
    }
    let _ = app.emit("ptyra://update", update);
}

fn emit_status(app: &AppHandle, server: &str, message: Option<String>) {
    emit_update(
        app,
        Update {
            status: Some(Status {
                lease: None,
                server: server.into(),
                message,
            }),
            ..Update::default()
        },
    );
}

fn apply_secure(state: &AppState) {
    let Ok(mut secure) = state.secure.lock() else {
        return;
    };
    let want = secure_input_wanted(secure.active, secure.secret);
    if want != secure.on {
        set_secure_input(want);
        secure.on = want;
    }
}

#[cfg(target_os = "macos")]
fn set_secure_input(on: bool) {
    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        fn EnableSecureEventInput() -> i32;
        fn DisableSecureEventInput() -> i32;
    }
    unsafe {
        if on {
            EnableSecureEventInput();
        } else {
            DisableSecureEventInput();
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn set_secure_input(_on: bool) {}

fn spawn_updates(app: AppHandle, session: &Session) {
    let rx = session.updates();
    thread::spawn(move || {
        while let Ok(update) = rx.recv() {
            if let Some(secret) = update.secret {
                if let Some(state) = app.try_state::<AppState>() {
                    if let Ok(mut secure) = state.secure.lock() {
                        secure.secret = secret;
                    }
                    apply_secure(&state);
                }
            }
            emit_update(&app, update);
        }
    });
}

fn attach_now(app: &AppHandle, state: &AppState) {
    if state
        .inner
        .lock()
        .map(|inner| inner.refused)
        .unwrap_or(false)
    {
        return;
    }
    emit_status(app, "starting", None);
    match find_or_start(&state.loc, &state.ptyra) {
        Ok(Start::Refused(message)) => {
            if let Ok(mut inner) = state.inner.lock() {
                inner.refused = true;
                inner.session = None;
            }
            emit_status(app, "refused", Some(message));
        }
        Ok(Start::Mismatch { server, app: proto }) => {
            emit_status(
                app,
                "mismatch",
                Some(format!(
                    "server protocol {server} does not match app protocol {proto}"
                )),
            );
        }
        Ok(Start::Attached | Start::Started) => match Session::attach(&state.loc) {
            Ok(session) => {
                spawn_updates(app.clone(), &session);
                if let Ok(mut inner) = state.inner.lock() {
                    inner.session = Some(session);
                }
            }
            Err(error) => {
                let message = error.to_string();
                let refused = message.contains("pane") || message.contains("attach");
                if refused {
                    if let Ok(mut inner) = state.inner.lock() {
                        inner.refused = true;
                    }
                    emit_status(app, "refused", Some(message));
                } else {
                    emit_status(app, "down", Some(message));
                }
            }
        },
        Err(error) => emit_status(app, "down", Some(error.to_string())),
    }
}

fn drop_session(state: &AppState) {
    if let Ok(mut inner) = state.inner.lock() {
        inner.session = None;
    }
    if let Ok(mut secure) = state.secure.lock() {
        secure.secret = false;
        secure.active = false;
    }
    apply_secure(state);
}

fn read_panels(path: &Path) -> Panels {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_panels(path: &Path, panels: &Panels) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(
        path,
        serde_json::to_vec_pretty(panels).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn show(pane: String, state: State<AppState>) -> Result<(), String> {
    state.with_session(|session| session.show(&pane).map_err(|e| e.to_string()))
}

#[tauri::command]
fn send_keys(keys: String, state: State<AppState>) -> Result<(), String> {
    state.with_session(|session| session.send_keys(&keys).map_err(|e| e.to_string()))
}

#[tauri::command]
fn paste(text: String, state: State<AppState>) -> Result<(), String> {
    state.with_session(|session| session.paste(&text).map_err(|e| e.to_string()))
}

#[tauri::command]
fn answer(ask_id: String, choice: String, state: State<AppState>) -> Result<(), String> {
    state.with_session(|session| session.answer(&ask_id, &choice).map_err(|e| e.to_string()))
}

#[tauri::command]
fn focus(state: State<AppState>) -> Result<(), String> {
    state.with_session(|session| session.focus().map_err(|e| e.to_string()))
}

#[tauri::command]
fn resize(rows: u16, cols: u16, state: State<AppState>) -> Result<(), String> {
    state.with_session(|session| session.resize(rows, cols).map_err(|e| e.to_string()))
}

#[tauri::command]
fn create_tab(state: State<AppState>) -> Result<(), String> {
    state.with_session(|session| {
        session
            .create_tab()
            .and_then(|pane| session.show(&pane))
            .map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn search_blocks(query: String, state: State<AppState>) -> Result<Vec<Block>, String> {
    state.with_session(|session| session.search_blocks(&query).map_err(|e| e.to_string()))
}

#[tauri::command]
fn get_panels(state: State<AppState>) -> Result<Panels, String> {
    let path = state.panels_path.lock().map_err(|e| e.to_string())?;
    Ok(read_panels(&path))
}

#[tauri::command]
fn set_panels(navigator: bool, history: bool, state: State<AppState>) -> Result<(), String> {
    let path = state.panels_path.lock().map_err(|e| e.to_string())?;
    write_panels(&path, &Panels { navigator, history })
}

#[tauri::command]
fn snapshot(state: State<AppState>) -> Result<Update, String> {
    state
        .latest
        .lock()
        .map(|latest| latest.clone())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn restart(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    if state.inner.lock().map_err(|e| e.to_string())?.refused {
        return Ok(());
    }
    drop_session(&state);
    attach_now(&app, &state);
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .menu(|handle| tauri::menu::Menu::default(handle))
        .setup(|app| {
            let bench_home = if bench::enabled() {
                Some(bench::BenchHome::prepare().map_err(std::io::Error::other)?)
            } else {
                None
            };
            let loc = if let Some(home) = &bench_home {
                Location {
                    control: home.loc.control.clone(),
                    grid_dir: home.loc.grid_dir.clone(),
                    state: home.loc.state.clone(),
                }
            } else {
                location()
            };
            let panels = if let Some(home) = &bench_home {
                home.panels_path()
            } else {
                app.path()
                    .app_config_dir()
                    .unwrap_or_else(|_| loc.state.clone())
                    .join("panels.json")
            };
            let state = AppState {
                loc,
                ptyra: locate_ptyra(),
                panels_path: Mutex::new(panels),
                inner: Mutex::new(Inner {
                    session: None,
                    refused: false,
                }),
                secure: Mutex::new(Secure {
                    active: true,
                    secret: false,
                    on: false,
                }),
                latest: Mutex::new(Update::default()),
            };
            app.manage(state);
            if let Some(home) = bench_home {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_always_on_top(true);
                    let _ = window.set_focus();
                }
                app.manage(home);
            }
            // Finding or starting the server can take seconds: the window opens first,
            // and a late UI reads the status through `snapshot`.
            let handle = app.handle().clone();
            thread::spawn(move || attach_now(&handle, &handle.state::<AppState>()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            show,
            send_keys,
            paste,
            answer,
            focus,
            resize,
            create_tab,
            search_blocks,
            get_panels,
            set_panels,
            snapshot,
            restart,
            bench::bench_mode,
            bench::bench_push,
            bench::bench_done,
            bench::bench_fail
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(active) => {
                if let Some(state) = window.try_state::<AppState>() {
                    if let Ok(mut secure) = state.secure.lock() {
                        secure.active = *active;
                    }
                    apply_secure(&state);
                    if *active {
                        let _ = state
                            .with_session(|session| session.focus().map_err(|e| e.to_string()));
                    }
                }
            }
            WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
                if let Some(state) = window.try_state::<AppState>() {
                    drop_session(&state);
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("ptyra desktop")
        .run(|app, event| {
            if matches!(event, RunEvent::Exit | RunEvent::ExitRequested { .. }) {
                if let Some(state) = app.try_state::<AppState>() {
                    drop_session(&state);
                }
                bench::on_exit(app);
            }
        });
}
