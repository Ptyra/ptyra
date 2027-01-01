#[cfg(target_os = "macos")]
mod badge;
mod bench;
mod iterm;
#[cfg(target_os = "macos")]
mod notify;
mod quit;
mod update;
#[cfg(any(windows, test))]
mod wsl;

use desk_core::{
    find_or_start, location, Block, Location, Notifications, Session, Start, Status, Update,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    sync::{Mutex, Once},
    thread,
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu},
    AppHandle, Emitter, Manager, RunEvent, State, WindowEvent,
};

#[cfg(target_os = "macos")]
#[tauri::command]
fn dictate(app: AppHandle) -> Result<(), String> {
    use objc2::{class, msg_send, runtime::AnyObject};

    app.run_on_main_thread(|| unsafe {
        let application: &AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![application, startDictation: std::ptr::null::<AnyObject>()];
    })
    .map_err(|error| error.to_string())
}

/// Secure event input is on only while the window is active and the shown pane has echo off.
pub fn secure_input_wanted(active: bool, secret: bool) -> bool {
    active && secret
}

const SPLIT_FULL: &str = "A tab holds at most two columns and two rows";
const DEST_CAP: usize = 10;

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
    sessions: HashMap<String, Session>,
    refused: bool,
    /// Open order. The first remaining tile emits tree, asks, agents, and status.
    order: Vec<String>,
    /// Pane whose `focus` was last called. Secure input and window activation follow it.
    focused: Option<String>,
    secrets: HashMap<String, bool>,
}

/// Event payload: `{ pane?: string, ...Update }`.
#[derive(Clone, Serialize)]
struct PaneUpdate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pane: Option<String>,
    #[serde(flatten)]
    update: Update,
}

pub struct AppState {
    updates: update::Updates,
    loc: Location,
    notification_poller: Once,
    ptyra: PathBuf,
    panels_path: Mutex<PathBuf>,
    inner: Mutex<Inner>,
    secure: Mutex<Secure>,
    latest: Mutex<Update>,
    screens: Mutex<HashMap<String, Update>>,
    split_right: Mutex<Option<MenuItem<tauri::Wry>>>,
    split_down: Mutex<Option<MenuItem<tauri::Wry>>>,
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
    } else if src.editor.is_some() || src.shown.is_some() {
        // Only the first pane's updates keep their status. `shown` marks a whole frame,
        // so no text there means the prompt is gone.
        dst.editor = src.editor;
    }
    if src.scrollback_rows.is_some() {
        dst.scrollback_rows = src.scrollback_rows;
    }
    if src.wheel.is_some() {
        dst.wheel = src.wheel;
    }
    if src.mouse.is_some() {
        dst.mouse = src.mouse;
    }
    if src.shown.is_some() {
        dst.shown = src.shown;
    }
    if src.secret.is_some() {
        dst.secret = src.secret;
    }
}

fn tile<'a, T>(sessions: &'a HashMap<String, T>, pane: &str) -> Result<&'a T, String> {
    sessions.get(pane).ok_or_else(|| format!("no tile {pane}"))
}

fn split_error(message: &str) -> String {
    if message == "Rejected" {
        SPLIT_FULL.to_string()
    } else {
        message.to_string()
    }
}

fn remember_in(list: &mut Vec<String>, dest: &str) {
    if dest.is_empty() {
        return;
    }
    list.retain(|seen| seen != dest);
    list.insert(0, dest.to_string());
    list.truncate(DEST_CAP);
}

fn destinations_path(panels: &Path) -> PathBuf {
    panels.with_file_name("destinations.json")
}

fn read_destinations(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_destinations(path: &Path, dests: &[String]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(
        path,
        serde_json::to_vec_pretty(dests).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn tag_update(primary: bool, update: Update) -> Update {
    let mut out = Update {
        screen: update.screen,
        screen_rows: update.screen_rows,
        blocks: update.blocks,
        shown: update.shown,
        secret: update.secret,
        scrollback_rows: update.scrollback_rows,
        wheel: update.wheel,
        mouse: update.mouse,
        editor: update.editor.clone(),
        ..Update::default()
    };
    if primary {
        out.tree = update.tree;
        out.asks = update.asks;
        out.agents = update.agents;
        out.status = update.status;
        if out.status.is_some() {
            out.editor = update.editor;
        }
    }
    out
}

impl AppState {
    fn with_tile<T>(
        &self,
        pane: &str,
        f: impl FnOnce(&Session) -> Result<T, String>,
    ) -> Result<T, String> {
        let inner = self.inner.lock().map_err(|e| e.to_string())?;
        f(tile(&inner.sessions, pane)?)
    }

    fn with_any<T>(&self, f: impl FnOnce(&Session) -> Result<T, String>) -> Result<T, String> {
        let inner = self.inner.lock().map_err(|e| e.to_string())?;
        let pane = inner
            .focused
            .as_deref()
            .filter(|pane| inner.sessions.contains_key(*pane))
            .or_else(|| inner.order.first().map(String::as_str))
            .ok_or_else(|| "no session".to_string())?;
        f(tile(&inner.sessions, pane)?)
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

fn emit_update(app: &AppHandle, pane: Option<String>, update: Update) {
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut latest) = state.latest.lock() {
            merge_update(&mut latest, update.clone());
        }
        if let Some(pane) = pane.as_deref() {
            if let Ok(mut screens) = state.screens.lock() {
                merge_update(screens.entry(pane.to_string()).or_default(), update.clone());
            }
        }
    }
    let _ = app.emit("ptyra://update", PaneUpdate { pane, update });
}

fn emit_status(app: &AppHandle, server: &str, message: Option<String>) {
    emit_update(
        app,
        None,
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

fn spawn_updates(app: AppHandle, pane: String, session: &Session) {
    let rx = session.updates();
    thread::spawn(move || {
        while let Ok(update) = rx.recv() {
            let Some(state) = app.try_state::<AppState>() else {
                break;
            };
            if state.updates.stopping() {
                continue;
            }
            if let Some(secret) = update.secret {
                if let Ok(mut inner) = state.inner.lock() {
                    inner.secrets.insert(pane.clone(), secret);
                    let focused = inner.focused.as_deref() == Some(pane.as_str());
                    drop(inner);
                    if focused {
                        if let Ok(mut secure) = state.secure.lock() {
                            secure.secret = secret;
                        }
                        apply_secure(&state);
                    }
                }
            }
            let primary = state
                .inner
                .lock()
                .ok()
                .and_then(|inner| inner.order.first().cloned())
                .as_deref()
                == Some(pane.as_str());
            let tagged = tag_update(primary, update);
            emit_update(&app, Some(pane.clone()), tagged);
        }
    });
}

fn insert_tile(app: &AppHandle, state: &AppState, pane: String, session: Session) {
    spawn_updates(app.clone(), pane.clone(), &session);
    if let Ok(mut inner) = state.inner.lock() {
        if !inner.sessions.contains_key(&pane) {
            inner.order.push(pane.clone());
        }
        inner.sessions.insert(pane.clone(), session);
        if inner.focused.is_none() {
            inner.focused = Some(pane);
        }
    }
}

fn open_tile_now(app: &AppHandle, state: &AppState, pane: &str) -> Result<(), String> {
    if state
        .inner
        .lock()
        .map(|inner| inner.refused)
        .unwrap_or(false)
    {
        return Err("attach refused".into());
    }
    if state
        .inner
        .lock()
        .map(|inner| inner.sessions.contains_key(pane))
        .unwrap_or(false)
    {
        return Ok(());
    }
    let session = Session::attach(&state.loc).map_err(|e| e.to_string())?;
    session.show(pane).map_err(|e| e.to_string())?;
    insert_tile(app, state, pane.to_string(), session);
    Ok(())
}

fn poll_notifications(app: AppHandle) {
    let state = app.state::<AppState>();
    loop {
        if state.updates.stopping() {
            thread::sleep(Duration::from_secs(1));
            continue;
        }
        if let Ok(mut stream) = Notifications::open(&state.loc) {
            loop {
                thread::sleep(Duration::from_millis(500));
                let Ok(notes) = stream.poll() else { break };
                for note in notes {
                    let _ = app.emit("ptyra://notification", note);
                }
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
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
                inner.sessions.clear();
                inner.order.clear();
                inner.focused = None;
                inner.secrets.clear();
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
            Ok(session) => match session.shown() {
                Ok(pane) if !pane.is_empty() => {
                    if let Err(error) = session.show(&pane) {
                        emit_status(app, "down", Some(error.to_string()));
                        return;
                    }
                    insert_tile(app, state, pane, session);
                    state.notification_poller.call_once(|| {
                        let app = app.clone();
                        thread::spawn(move || poll_notifications(app));
                    });
                    emit_status(app, "running", None);
                }
                Ok(_) => emit_status(app, "down", Some("no pane to show".into())),
                Err(error) => emit_status(app, "down", Some(error.to_string())),
            },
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

fn drop_sessions(state: &AppState) {
    if let Ok(mut inner) = state.inner.lock() {
        inner.sessions.clear();
        inner.order.clear();
        inner.focused = None;
        inner.secrets.clear();
    }
    if let Ok(mut screens) = state.screens.lock() {
        screens.clear();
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

fn app_menu(
    app: &AppHandle,
) -> tauri::Result<(Menu<tauri::Wry>, MenuItem<tauri::Wry>, MenuItem<tauri::Wry>)> {
    // Off macOS the default menu takes Ctrl+C, Ctrl+Z and others that belong to the shell,
    // and so would the Mac's Cmd+letter keys read as Ctrl+letter.
    let mac = cfg!(target_os = "macos");
    let menu = if mac {
        let menu = Menu::default(app)?;
        // The default Quit ends the app before it can ask about the server.
        if let Some(MenuItemKind::Submenu(first)) = menu.items()?.first() {
            let last = first.items()?.len().saturating_sub(1);
            first.remove_at(last)?;
            first.append(&MenuItem::with_id(
                app,
                "quit",
                "Quit ptyra",
                true,
                Some("Cmd+Q"),
            )?)?;
        }
        menu
    } else {
        Menu::new(app)?
    };
    let keys =
        |on_mac: &'static str, elsewhere: &'static str| Some(if mac { on_mac } else { elsewhere });
    let split_right = MenuItem::with_id(
        app,
        "split-right",
        "Split Right",
        true,
        keys("Cmd+D", "Ctrl+Shift+D"),
    )?;
    let split_down = MenuItem::with_id(
        app,
        "split-down",
        "Split Down",
        true,
        keys("Cmd+Shift+D", "Ctrl+Shift+E"),
    )?;
    let work_right = MenuItem::with_id(
        app,
        "work-right",
        "Split right in worktree",
        true,
        None::<&str>,
    )?;
    let work_down = MenuItem::with_id(
        app,
        "work-down",
        "Split down in worktree",
        true,
        None::<&str>,
    )?;
    let zoom = MenuItem::with_id(app, "zoom", "Zoom", true, Some("CmdOrCtrl+Shift+Enter"))?;
    let close = MenuItem::with_id(
        app,
        "close-pane",
        "Close Pane",
        true,
        Some("CmdOrCtrl+Shift+W"),
    )?;
    let left = MenuItem::with_id(
        app,
        "focus-left",
        "Focus Left",
        true,
        Some("CmdOrCtrl+Alt+Left"),
    )?;
    let right = MenuItem::with_id(
        app,
        "focus-right",
        "Focus Right",
        true,
        Some("CmdOrCtrl+Alt+Right"),
    )?;
    let up = MenuItem::with_id(app, "focus-up", "Focus Up", true, Some("CmdOrCtrl+Alt+Up"))?;
    let down = MenuItem::with_id(
        app,
        "focus-down",
        "Focus Down",
        true,
        Some("CmdOrCtrl+Alt+Down"),
    )?;
    let go = MenuItem::with_id(
        app,
        "go-to-pane",
        "Go to Pane...",
        true,
        keys("Cmd+P", "Ctrl+Shift+P"),
    )?;
    let pane = Submenu::with_items(
        app,
        "Pane",
        true,
        &[
            &go,
            &PredefinedMenuItem::separator(app)?,
            &split_right,
            &split_down,
            &work_right,
            &work_down,
            &zoom,
            &close,
            &left,
            &right,
            &up,
            &down,
        ],
    )?;
    menu.append(&pane)?;
    Ok((menu, split_right, split_down))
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
fn open_tile(pane: String, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    open_tile_now(&app, &state, &pane)
}

#[tauri::command]
fn close_tile(pane: String, state: State<AppState>) -> Result<(), String> {
    let mut inner = state.inner.lock().map_err(|e| e.to_string())?;
    inner.sessions.remove(&pane);
    inner.order.retain(|id| id != &pane);
    inner.secrets.remove(&pane);
    if inner.focused.as_deref() == Some(pane.as_str()) {
        inner.focused = inner.order.first().cloned();
        let secret = inner
            .focused
            .as_ref()
            .and_then(|id| inner.secrets.get(id).copied())
            .unwrap_or(false);
        drop(inner);
        if let Ok(mut screens) = state.screens.lock() {
            screens.remove(&pane);
        }
        if let Ok(mut secure) = state.secure.lock() {
            secure.secret = secret;
        }
        apply_secure(&state);
        return Ok(());
    }
    drop(inner);
    if let Ok(mut screens) = state.screens.lock() {
        screens.remove(&pane);
    }
    Ok(())
}

#[tauri::command]
fn scroll(
    pane: String,
    rows: u16,
    delta: i32,
    state: State<AppState>,
) -> Result<serde_json::Value, String> {
    state.with_tile(&pane, |session| {
        session.scroll(rows, delta).map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn wheel(
    pane: String,
    row: u16,
    col: u16,
    lines: i32,
    state: State<AppState>,
) -> Result<(), String> {
    state.with_tile(&pane, |session| {
        session.wheel(row, col, lines).map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn mouse(pane: String, event: desk_core::Mouse, state: State<AppState>) -> Result<(), String> {
    state.with_tile(&pane, |session| {
        session.mouse(&event).map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn send_keys(pane: String, keys: String, state: State<AppState>) -> Result<(), String> {
    state.with_tile(&pane, |session| {
        session.send_keys(&keys).map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn paste(pane: String, text: String, state: State<AppState>) -> Result<(), String> {
    state.with_tile(&pane, |session| {
        session.paste(&text).map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn answer(
    pane: String,
    ask_id: String,
    choice: String,
    state: State<AppState>,
) -> Result<(), String> {
    state.with_tile(&pane, |session| {
        session.answer(&ask_id, &choice).map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn focus(pane: String, state: State<AppState>) -> Result<(), String> {
    state.with_tile(&pane, |session| session.focus().map_err(|e| e.to_string()))?;
    let secret = {
        let mut inner = state.inner.lock().map_err(|e| e.to_string())?;
        inner.focused = Some(pane.clone());
        inner.secrets.get(&pane).copied().unwrap_or(false)
    };
    if let Ok(mut secure) = state.secure.lock() {
        secure.secret = secret;
    }
    apply_secure(&state);
    Ok(())
}

#[tauri::command]
fn resize(pane: String, rows: u16, cols: u16, state: State<AppState>) -> Result<(), String> {
    state.with_tile(&pane, |session| {
        session.resize(rows, cols).map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn search_blocks(
    pane: String,
    query: String,
    state: State<AppState>,
) -> Result<Vec<Block>, String> {
    state.with_tile(&pane, |session| {
        session
            .search_pane(&pane, &query)
            .map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn split(
    pane: String,
    direction: String,
    ssh: Option<String>,
    branch: Option<String>,
    base: Option<String>,
    state: State<AppState>,
) -> Result<String, String> {
    let dest = ssh.as_deref().filter(|dest| !dest.is_empty());
    state.with_any(|session| {
        session
            .split(&pane, &direction, dest, branch.as_deref(), base.as_deref())
            .map_err(|e| split_error(&e.to_string()))
    })
}

#[tauri::command]
fn close_pane(pane: String, state: State<AppState>) -> Result<(), String> {
    state.with_any(|session| session.close_pane(&pane).map_err(|e| e.to_string()))
}

#[tauri::command]
fn zoom(pane: String, state: State<AppState>) -> Result<(), String> {
    state.with_any(|session| session.zoom(&pane).map_err(|e| e.to_string()))
}

#[tauri::command]
fn recent_destinations(state: State<AppState>) -> Result<Vec<String>, String> {
    let panels = state.panels_path.lock().map_err(|e| e.to_string())?;
    Ok(read_destinations(&destinations_path(&panels)))
}

#[tauri::command]
fn remember_destination(dest: String, state: State<AppState>) -> Result<(), String> {
    let panels = state.panels_path.lock().map_err(|e| e.to_string())?;
    let path = destinations_path(&panels);
    let mut dests = read_destinations(&path);
    remember_in(&mut dests, dest.trim());
    write_destinations(&path, &dests)
}

#[tauri::command]
fn rename(kind: String, id: String, title: String, state: State<AppState>) -> Result<(), String> {
    state.with_any(|session| {
        session
            .rename(&kind, &id, &title)
            .map_err(|e| e.to_string())
    })
}

#[tauri::command]
fn create_tab(app: AppHandle, state: State<AppState>) -> Result<String, String> {
    let pane = state.with_any(|session| session.create_tab().map_err(|e| e.to_string()))?;
    open_tile_now(&app, &state, &pane)?;
    Ok(pane)
}

#[tauri::command]
async fn chat_action(action: desk_core::ChatAction) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || desk_core::chat_action(action))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn complete(chat: serde_json::Value) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || Session::complete(chat))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cancel(id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || Session::cancel(&id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn borders(
    save: Option<desk_core::Borders>,
    state: State<AppState>,
) -> Result<desk_core::Borders, String> {
    state.loc.borders(save).map_err(|e| e.to_string())
}

#[tauri::command]
fn guards(
    save: Option<serde_json::Value>,
    state: State<AppState>,
) -> Result<serde_json::Value, String> {
    state.with_any(|session| session.guards(save).map_err(|e| e.to_string()))
}

#[tauri::command]
fn look(
    save: Option<serde_json::Value>,
    state: State<AppState>,
) -> Result<serde_json::Value, String> {
    state.with_any(|session| session.look(save).map_err(|e| e.to_string()))
}

#[tauri::command]
fn iterm_colors() -> Result<Option<iterm::Colors>, String> {
    #[cfg(not(target_os = "macos"))]
    {
        Ok(None)
    }
    #[cfg(target_os = "macos")]
    {
        let Some(home) = env::var_os("HOME") else {
            return Ok(None);
        };
        let path = PathBuf::from(home).join("Library/Preferences/com.googlecode.iterm2.plist");
        let Ok(bytes) = fs::read(&path) else {
            return Ok(None);
        };
        Ok(iterm::colors(&bytes))
    }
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
fn extensions(state: State<AppState>) -> Result<serde_json::Value, String> {
    state.with_any(|session| session.extensions().map_err(|e| e.to_string()))
}

#[tauri::command]
fn extension_events(
    since: Option<u64>,
    state: State<AppState>,
) -> Result<serde_json::Value, String> {
    state.with_any(|session| session.extension_events(since).map_err(|e| e.to_string()))
}

/// A page that is not the app's own. The app window never shows one.
fn is_external(url: &tauri::Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && !matches!(url.host_str(), Some("tauri.localhost"))
        && !(tauri::is_dev() && url.host_str() == Some("localhost"))
}

fn open_external(url: &tauri::Url) {
    if !is_external(url) {
        return;
    }
    let mut command = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut command = std::process::Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        std::process::Command::new("xdg-open")
    };
    command.arg(url.as_str());
    thread::spawn(move || {
        if let Err(error) = command.status() {
            eprintln!("cannot open a link: {error}");
        }
    });
}

/// Off the main thread and the session lock: an install can take a minute.
#[tauri::command(async)]
fn extension(action: String, name: String, state: State<AppState>) -> Result<(), String> {
    let change = state.with_any(|s| s.extension(&action, &name).map_err(|e| e.to_string()))?;
    change().map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn github(
    action: String,
    params: serde_json::Value,
    state: State<AppState>,
) -> Result<serde_json::Value, String> {
    let call = state.with_any(|s| s.github(&action, params).map_err(|e| e.to_string()))?;
    call().map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn telegram(
    action: String,
    params: serde_json::Value,
    state: State<AppState>,
) -> Result<serde_json::Value, String> {
    let call = state.with_any(|s| s.telegram(&action, params).map_err(|e| e.to_string()))?;
    call().map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn slack(
    action: String,
    params: serde_json::Value,
    state: State<AppState>,
) -> Result<serde_json::Value, String> {
    let call = state.with_any(|s| s.slack(&action, params).map_err(|e| e.to_string()))?;
    call().map_err(|e| e.to_string())
}

#[tauri::command]
fn pane_reply(pane: String, state: State<AppState>) -> Result<String, String> {
    state.with_any(|session| session.pane_reply(&pane).map_err(|e| e.to_string()))
}

#[tauri::command]
fn pane_remote(pane: String, to: Option<String>, state: State<AppState>) -> Result<(), String> {
    state.with_any(|session| {
        session
            .pane_remote(&pane, to.as_deref())
            .map_err(|e| e.to_string())
    })
}

#[tauri::command(async)]
fn open_extension(name: String, state: State<AppState>) -> Result<String, String> {
    #[cfg(unix)]
    let link = desk_core::open_extension(&state.loc, &name);
    #[cfg(windows)]
    let link = fs::read_to_string(&state.loc.control).and_then(|distro| {
        let mut cmd = desk_core::wsl::command()?;
        cmd.args(["-d", &distro, "--exec", "ptyra", "extension", "run", &name]);
        desk_core::launch(cmd, &name)
    });
    link.map_err(|e| e.to_string())
}

#[tauri::command]
fn snapshot(state: State<AppState>) -> Result<Vec<PaneUpdate>, String> {
    let latest = state
        .latest
        .lock()
        .map(|latest| latest.clone())
        .map_err(|e| e.to_string())?;
    let focused = state
        .inner
        .lock()
        .ok()
        .and_then(|inner| inner.focused.clone());
    let screens = state.screens.lock().map_err(|e| e.to_string())?;
    Ok(snapshot_of(latest, &screens, focused.as_deref()))
}

/// The whole-window update with the focused pane's screen, then every pane's own. A
/// listener that starts after a pane's first full screen has only this to apply row
/// updates to.
fn snapshot_of(
    mut latest: Update,
    screens: &HashMap<String, Update>,
    focused: Option<&str>,
) -> Vec<PaneUpdate> {
    if let Some(update) = focused.and_then(|pane| screens.get(pane)) {
        merge_update(&mut latest, update.clone());
    }
    let whole = PaneUpdate {
        pane: None,
        update: latest,
    };
    std::iter::once(whole)
        .chain(screens.iter().map(|(pane, update)| PaneUpdate {
            pane: Some(pane.clone()),
            update: update.clone(),
        }))
        .collect()
}

#[tauri::command]
fn set_split_menu(right: bool, down: bool, state: State<AppState>) -> Result<(), String> {
    if let Some(item) = state
        .split_right
        .lock()
        .map_err(|e| e.to_string())?
        .as_ref()
    {
        item.set_enabled(right).map_err(|e| e.to_string())?;
    }
    if let Some(item) = state.split_down.lock().map_err(|e| e.to_string())?.as_ref() {
        item.set_enabled(down).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn bounce(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
}

#[tauri::command]
fn set_badge(app: AppHandle, count: u32) {
    #[cfg(target_os = "macos")]
    let _ = app.run_on_main_thread(move || badge::set(count));
    #[cfg(not(target_os = "macos"))]
    let _ = (app, count);
}

#[tauri::command]
fn notify(title: String, body: String, pane: String) {
    #[cfg(target_os = "macos")]
    notify::post(&title, &body, &pane);
    #[cfg(windows)]
    {
        let _ = pane;
        if let Err(err) = wsl::toast(&title, &body) {
            eprintln!("Ptyra notification failed: {err}");
        }
    }
    #[cfg(target_os = "linux")]
    {
        let _ = pane;
        thread::spawn(move || {
            let _ = std::process::Command::new("notify-send")
                .args(["--app-name=Ptyra", "--", &title, &body])
                .status();
        });
    }
}

#[tauri::command]
async fn wsl_setup(
    app: AppHandle,
    distro: Option<String>,
    install: bool,
) -> Result<Option<Vec<String>>, String> {
    #[cfg(unix)]
    {
        let _ = (app, distro, install);
        Ok(None)
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let names = wsl::list().map_err(|e| e.to_string())?;
            let state = app.state::<AppState>();
            if let Some(name) = distro {
                if !names.contains(&name) {
                    return Err("Choose an installed WSL2 distribution".to_owned());
                }
                if !wsl::installed(&name).map_err(|e| e.to_string())? {
                    if !install {
                        return Ok(Some(vec![name]));
                    }
                    wsl::install(&app, &name).map_err(|e| e.to_string())?;
                }
                fs::create_dir_all(&state.loc.state).map_err(|e| e.to_string())?;
                fs::write(&state.loc.control, name).map_err(|e| e.to_string())?;
            } else {
                let saved = fs::read_to_string(&state.loc.control).unwrap_or_default();
                if !names.contains(&saved) || !wsl::installed(&saved).map_err(|e| e.to_string())? {
                    return Ok(Some(names));
                }
            }
            attach_now(&app, &state);
            Ok(None)
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

#[tauri::command]
fn restart(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let _guard = state
        .updates
        .pending
        .try_lock()
        .map_err(|_| "Update in progress")?;
    if state.inner.lock().map_err(|e| e.to_string())?.refused {
        return Ok(());
    }
    drop_sessions(&state);
    attach_now(&app, &state);
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            notify::setup(app.handle());
            let (menu, split_right, split_down) = app_menu(app.handle())?;
            app.set_menu(menu)?;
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
                updates: update::Updates::default(),
                loc,
                notification_poller: Once::new(),
                ptyra: locate_ptyra(),
                panels_path: Mutex::new(panels),
                inner: Mutex::new(Inner {
                    sessions: HashMap::new(),
                    refused: false,
                    order: Vec::new(),
                    focused: None,
                    secrets: HashMap::new(),
                }),
                secure: Mutex::new(Secure {
                    active: true,
                    secret: false,
                    on: false,
                }),
                latest: Mutex::new(Update::default()),
                screens: Mutex::new(HashMap::new()),
                split_right: Mutex::new(Some(split_right)),
                split_down: Mutex::new(Some(split_down)),
            };
            app.manage(state);
            let window = app.config().app.windows[0].clone();
            tauri::WebviewWindowBuilder::from_config(app.handle(), &window)?
                .on_new_window(|url, _| {
                    open_external(&url);
                    tauri::webview::NewWindowResponse::Deny
                })
                .on_navigation(|url| {
                    let ours = !is_external(url);
                    if !ours {
                        open_external(url);
                    }
                    ours
                })
                .build()?;
            if let Some(home) = bench_home {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_always_on_top(true);
                    let _ = window.set_focus();
                }
                app.manage(home);
            }
            // Finding or starting the server can take seconds: the window opens first,
            // and a late UI reads the status through `snapshot`.
            #[cfg(unix)]
            {
                let handle = app.handle().clone();
                thread::spawn(move || attach_now(&handle, &handle.state::<AppState>()));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            wsl_setup,
            open_tile,
            close_tile,
            scroll,
            wheel,
            mouse,
            send_keys,
            paste,
            answer,
            focus,
            resize,
            search_blocks,
            split,
            close_pane,
            zoom,
            recent_destinations,
            remember_destination,
            rename,
            create_tab,
            chat_action,
            complete,
            cancel,
            borders,
            look,
            guards,
            iterm_colors,
            extensions,
            extension,
            extension_events,
            github,
            telegram,
            slack,
            pane_remote,
            pane_reply,
            open_extension,
            get_panels,
            set_panels,
            snapshot,
            set_split_menu,
            bounce,
            set_badge,
            notify,
            restart,
            update::update_status,
            #[cfg(target_os = "macos")]
            dictate,
            update::set_auto_check,
            update::check_update,
            update::install_update,
            update::restart_server,
            quit::quit,
            bench::bench_mode,
            bench::bench_push,
            bench::bench_done,
            bench::bench_fail
        ])
        .on_menu_event(|app, event| {
            let id = event.id().0.as_str();
            if id == "quit" {
                quit::ask(app);
            }
            if matches!(
                id,
                "go-to-pane"
                    | "split-right"
                    | "split-down"
                    | "work-right"
                    | "work-down"
                    | "zoom"
                    | "close-pane"
                    | "focus-left"
                    | "focus-right"
                    | "focus-up"
                    | "focus-down"
            ) {
                let _ = app.emit("ptyra://menu", id.to_string());
            }
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(active) => {
                let _ = window.emit("ptyra://window-focus", *active);
                if let Some(state) = window.try_state::<AppState>() {
                    if let Ok(mut secure) = state.secure.lock() {
                        secure.active = *active;
                    }
                    apply_secure(&state);
                    if *active {
                        let focused = state
                            .inner
                            .lock()
                            .ok()
                            .and_then(|inner| inner.focused.clone());
                        if let Some(pane) = focused {
                            let _ = state.with_tile(&pane, |session| {
                                session.focus().map_err(|e| e.to_string())
                            });
                        }
                    }
                }
            }
            WindowEvent::CloseRequested { api, .. } if quit::asks() => {
                api.prevent_close();
                quit::ask(window.app_handle());
            }
            WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
                if let Some(state) = window.try_state::<AppState>() {
                    drop_sessions(&state);
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("ptyra desktop")
        .run(|app, event| match event {
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => {
                let _ = app.emit("ptyra://dock-click", ());
            }
            RunEvent::Exit | RunEvent::ExitRequested { .. } => {
                if let Some(state) = app.try_state::<AppState>() {
                    drop_sessions(&state);
                }
                bench::on_exit(app);
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn a_snapshot_has_every_open_pane() {
        let screens = ["p1", "p2"]
            .map(|pane| {
                let shown = Some(pane.to_string());
                let update = Update {
                    shown,
                    ..Update::default()
                };
                (pane.to_string(), update)
            })
            .into();
        let got = snapshot_of(Update::default(), &screens, Some("p1"));
        assert_eq!(got[0].pane, None);
        assert_eq!(got[0].update.shown.as_deref(), Some("p1"));
        let mut panes: Vec<_> = got[1..].iter().map(|u| u.pane.as_deref()).collect();
        panes.sort();
        assert_eq!(panes, [Some("p1"), Some("p2")]);
    }

    /// Typed text belongs to the prompt. The saved copy drops it once the command runs,
    /// also for a pane whose updates carry no status.
    #[test]
    fn a_saved_pane_forgets_the_typed_line_once_it_runs() {
        let mut saved = Update::default();
        for editor in [Some("claude"), None] {
            let update = Update {
                shown: Some("p2".into()),
                editor: editor.map(Into::into),
                status: Some(Status {
                    lease: None,
                    server: "running".into(),
                    message: None,
                }),
                ..Update::default()
            };
            merge_update(&mut saved, tag_update(false, update));
            assert_eq!(saved.editor.as_deref(), editor);
        }
    }

    struct FakeTile {
        keys: Mutex<Vec<String>>,
    }

    impl FakeTile {
        fn new() -> Self {
            Self {
                keys: Mutex::new(Vec::new()),
            }
        }

        fn send_keys(&self, keys: &str) -> Result<(), String> {
            self.keys.lock().unwrap().push(keys.to_string());
            Ok(())
        }
    }

    fn send_keys_to(
        sessions: &HashMap<String, FakeTile>,
        pane: &str,
        keys: &str,
    ) -> Result<(), String> {
        tile(sessions, pane)?.send_keys(keys)
    }

    #[test]
    fn routes_by_pane() {
        let mut sessions = HashMap::new();
        sessions.insert("p1".into(), FakeTile::new());
        sessions.insert("p2".into(), FakeTile::new());
        send_keys_to(&sessions, "p2", "echo only-p2\r").unwrap();
        assert!(sessions["p1"].keys.lock().unwrap().is_empty());
        assert_eq!(
            &*sessions["p2"].keys.lock().unwrap(),
            &["echo only-p2\r".to_string()]
        );
    }

    #[test]
    fn destinations_are_mru_and_capped() {
        let mut dests = Vec::new();
        for dest in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "a"] {
            remember_in(&mut dests, dest);
        }
        assert_eq!(dests.len(), 10);
        assert_eq!(dests[0], "a");
        assert_eq!(
            dests,
            vec!["a", "k", "j", "i", "h", "g", "f", "e", "d", "c"]
        );
        let unique: std::collections::HashSet<_> = dests.iter().collect();
        assert_eq!(unique.len(), dests.len());
    }

    #[test]
    fn refused_split_explains_why() {
        assert_eq!(
            split_error("Rejected"),
            "A tab holds at most two columns and two rows"
        );
        assert_eq!(split_error("UnknownPane"), "UnknownPane");
    }
}
