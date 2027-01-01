//! One command bus. JSON-RPC is a view of it, not a second behavior.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::blocks::BlockIds;
use crate::layout::{chat_belongs, chat_name_ok, Layout, Record, SplitError};
use crate::live::{rpc_error, rpc_ok, Live, PendingWait, Wait};
use crate::{Index, Mouse, MouseAction, MouseButton, Screen};

pub type WorktreeFinish = Box<dyn FnOnce(&mut Bus) -> String + Send>;
type WorktreeJob = Box<dyn FnOnce() -> WorktreeFinish + Send>;

struct Event {
    id: u64,
    kind: String,
    body: Value,
}

// Freeze primary rows while browsing so output cannot move a search result.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Navigation {
    lines: Vec<String>,
    styles: Vec<Vec<crate::StyleRun>>,
    prompts: Vec<usize>,
    #[serde(skip)]
    top: usize,
    #[serde(skip)]
    rows: usize,
}

impl Navigation {
    fn append(&mut self, history: crate::PrimaryHistory) {
        let offset = self.lines.len();
        self.prompts
            .extend(history.prompts.into_iter().map(|y| offset + y));
        self.lines.extend(history.text.lines().map(str::to_owned));
        self.styles.extend(history.styles);
    }

    fn trim(&mut self) {
        // Bound retained text and formatting together, keeping complete rows.
        let mut budget = 4 * 1024 * 1024usize;
        let mut start = self.lines.len();
        while start > 0 {
            let i = start - 1;
            let size = self.lines[i].len() + 32 + self.styles[i].len() * 256;
            let Some(left) = budget.checked_sub(size) else {
                break;
            };
            budget = left;
            start = i;
        }
        self.lines.drain(..start);
        self.styles.drain(..start);
        self.prompts = self
            .prompts
            .iter()
            .filter_map(|y| y.checked_sub(start))
            .collect();
    }

    fn bottom(&self) -> usize {
        self.lines.len().saturating_sub(self.rows)
    }
    fn page(&self) -> Value {
        json!({"top":self.top,"lines": &self.lines[self.top..(self.top+self.rows).min(self.lines.len())]})
    }
}

impl View {
    fn show(&mut self, pane: &str) {
        if self.shown.as_deref() != Some(pane) {
            self.shown = Some(pane.to_owned());
            self.navigation = None;
            self.scroll = 0;
            self.selection = None;
        }
    }
}

struct View {
    shown: Option<String>,
    token: String,
    principal: String,
    navigation: Option<Navigation>,
    id: String,
    scroll: u64,
    selection: Option<String>,
    clipboard: Option<String>,
    focused: bool,
    notices: Vec<Value>,
    seen_names: Vec<String>,
    badge_seen: bool,
    badge_failed: bool,
    /// The client passed `caps: ["images"]` to `view.attach` (M30).
    images: bool,
    /// The client passed `caps: ["kitty"]`: it encodes input with the pane's kitty flags (M33).
    kitty: bool,
    /// The client's reported appearance: `Some(true)` dark. `None` is unknown (M33).
    appearance: Option<bool>,
}

/// Bytes of primary-screen text kept per pane for `view.search`.
const PRIMARY_LOG_CAP: usize = 4 << 20;

struct Claim {
    owner: String,
    /// Only a view's token may call it (M56).
    view_only: bool,
}

/// A call on its way to the extension that claims its method.
pub struct ExtCall {
    pub owner: String,
    pub request: Value,
    pub timeout: Duration,
}

pub struct Bus {
    view_secret: String,
    layout: Layout,
    lives: HashMap<String, Live>,
    block_ids: BlockIds,
    previous: Option<(Rc<Index>, u64)>,
    primary: String,
    events: Vec<Event>,
    next_event: u64,
    staged_pane: Option<String>,
    /// Where the left button went down, until it moves off that cell or comes up.
    left_press: Option<(String, Value, Value)>,
    views: Vec<View>,
    next_view: u64,
    primary_log: HashMap<String, String>,
    account: Option<String>,
    /// Panes whose program has echo off for line input, read from the PTY each loop.
    secret: HashSet<String>,
    /// Panes whose shell, not a program it runs, reads the terminal (M65).
    /// The program (pid, start time) that reads each pane's terminal, and the one that did
    /// when its agent last reported.
    front: HashMap<String, (i32, u64)>,
    agent_front: HashMap<String, (i32, u64)>,
    /// Each pane's (alternate screen, mouse tracking), read from its emulator each loop.
    flags: HashMap<String, (bool, bool)>,
    /// Each open pane's Kitty image side table, read from its emulator each loop.
    images: HashMap<String, Vec<crate::kitty::Image>>,
    vt: HashMap<String, crate::VtState>,
    /// Each pane's emulator, for the cursor and `view.inspect` (M35).
    screens: HashMap<String, std::sync::Arc<std::sync::Mutex<crate::Screen>>>,
    /// The tree as last written to `layout.json`, so an unchanged tree is not rewritten.
    saved_layout: String,
    restored: HashMap<String, Navigation>,
    state_dir: PathBuf,
    installed: HashMap<String, crate::extensions::Installed>,
    ext_state: HashMap<String, String>,
    claims: HashMap<String, Claim>,
    labels: HashMap<String, Vec<Value>>,
    origin_fd3: Option<String>,
    origin_conn: u64,
    origin_outside: bool,
    registered: HashMap<u64, String>,
    ext_jobs: Vec<ExtCmd>,
    look: crate::look::Look,
    guards: crate::guard::Guards,
    repaint: bool,
    /// The next write is a chat paste (M65).
    chat_mark: bool,
    /// Pasted panes and when each gets its Enter.
    chat_enters: Vec<(String, Instant)>,
    /// Open and recently decided chat questions. Text stays in memory (M65).
    questions: Vec<ChatQuestion>,
}

struct ChatQuestion {
    id: String,
    pane: String,
    to: String,
    decision: Option<String>,
    opened: Instant,
}

#[derive(Clone, Debug)]
pub enum ExtCmd {
    Start(String),
    Stop(String),
}

fn first_open(layout: &Layout) -> Option<String> {
    layout
        .pane_infos()
        .into_iter()
        .find(|pane| !pane.ended && !pane.aborted)
        .map(|pane| pane.id)
}

impl Bus {
    pub fn open() -> Self {
        Self::new("zsh", "/tmp/ptyra-test.sock", None)
    }

    pub fn new(shell: &str, socket: &str, cwd: Option<PathBuf>) -> Self {
        let layout = Layout::open(shell, socket, cwd, true);
        Self::from_layout(layout)
    }

    /// Loads a saved tree when one exists. Otherwise starts a fresh workspace.
    pub fn resume(shell: &str, socket: &str, cwd: Option<PathBuf>, saved: &Path) -> Self {
        if let Ok(mut layout) = Layout::load(saved) {
            if first_open(&layout).is_none() {
                layout = layout.restart(shell, socket, cwd);
            } else {
                layout.retarget(socket);
            }
            let mut bus = Self::from_layout(layout);
            let path = saved.with_file_name("scrollback.json");
            if path.exists() {
                match std::fs::read(path)
                    .and_then(|bytes| serde_json::from_slice(&bytes).map_err(std::io::Error::other))
                {
                    Ok(saved) => bus.restored = saved,
                    Err(e) => eprintln!("cannot restore scrollback: {e}"),
                }
                bus.restored.retain(|id, nav| {
                    bus.lives.contains_key(id) && nav.lines.len() == nav.styles.len()
                });
            }
            return bus;
        }
        Self::new(shell, socket, cwd)
    }

    fn from_layout(mut layout: Layout) -> Self {
        let primary = first_open(&layout).unwrap_or_default();
        let block_ids = BlockIds::default();
        let mut lives = HashMap::new();
        for pane in layout.pane_infos() {
            if !pane.ended {
                let mut live = Live::with_ids(block_ids.clone());
                live.resume = layout.take_agent(&pane.id);
                lives.insert(pane.id, live);
            }
        }
        Self {
            view_secret: credential().expect("view secret entropy"),
            layout,
            lives,
            block_ids,
            previous: None,
            primary,
            events: Vec::new(),
            next_event: 0,
            staged_pane: None,
            left_press: None,
            views: Vec::new(),
            next_view: 1,
            primary_log: HashMap::new(),
            saved_layout: String::new(),
            restored: HashMap::new(),
            account: None,
            secret: HashSet::new(),
            front: HashMap::new(),
            agent_front: HashMap::new(),
            flags: HashMap::new(),
            images: HashMap::new(),
            vt: HashMap::new(),
            screens: HashMap::new(),
            state_dir: PathBuf::from("/tmp/ptyra-test.state"),
            installed: HashMap::new(),
            ext_state: HashMap::new(),
            claims: HashMap::new(),
            labels: HashMap::new(),
            origin_fd3: None,
            origin_conn: 0,
            origin_outside: false,
            registered: HashMap::new(),
            ext_jobs: Vec::new(),
            look: crate::look::Look::default(),
            guards: crate::guard::Guards::default(),
            repaint: false,
            chat_mark: false,
            chat_enters: Vec::new(),
            questions: Vec::new(),
        }
    }

    pub fn set_state_dir(&mut self, state: PathBuf) {
        self.installed = crate::extensions::load_state(&state);
        self.look = crate::look::Look::load(&state);
        self.guards = crate::guard::Guards::load(&state);
        self.state_dir = state;
    }

    pub fn set_origin(&mut self, outside: bool, fd3: Option<String>, conn: u64) {
        self.origin_outside = outside;
        self.origin_fd3 = fd3;
        self.origin_conn = conn;
    }

    pub fn take_ext_jobs(&mut self) -> Vec<ExtCmd> {
        std::mem::take(&mut self.ext_jobs)
    }

    /// The call to forward when an extension claims this method, or the reply that refuses it.
    pub fn claimed_call(&self, request: &str) -> Option<Result<ExtCall, String>> {
        let mut request: Value = serde_json::from_str(request).ok()?;
        let claim = self.claims.get(request.get("method")?.as_str()?)?;
        if claim.view_only {
            if !self.view_token_ok(&request["params"]) {
                return Some(Err(rpc_error(&request["id"], "Rejected")));
            }
            // The extension must not learn a view's token.
            let params = request["params"].as_object_mut()?;
            params.remove("client");
            params.remove("token");
        }
        Some(Ok(ExtCall {
            owner: claim.owner.clone(),
            request,
            timeout: Duration::from_secs(if claim.view_only { 60 } else { 5 }),
        }))
    }

    pub fn extension_disconnected(&mut self, name: &str) {
        self.extension_stopped(name);
        if self.installed.get(name).is_some_and(|item| item.enabled) {
            self.ext_state.insert(name.to_string(), "crashed".into());
            self.push("extensions", json!({"name": name, "state": "crashed"}));
        }
    }

    pub fn extension_stopped(&mut self, name: &str) {
        self.claims.retain(|_, claim| claim.owner != name);
        self.clear_extension_ui(name);
        self.registered.retain(|_, owner| owner != name);
    }

    /// A view extension runs for as long as one of its connections is open.
    pub fn connection_closed(&mut self, conn: u64) {
        let Some(name) = self.registered.remove(&conn) else {
            return;
        };
        if self.registered.values().any(|owner| *owner == name) {
            return;
        }
        self.extension_stopped(&name);
        self.ext_state.remove(&name);
        self.push("extensions", json!({"name": name, "state": "not running"}));
    }

    pub fn extension_enabled(&self, name: &str) -> bool {
        self.installed.get(name).is_some_and(|item| item.enabled)
    }

    pub fn set_ext_state(&mut self, name: &str, state: &str) {
        self.ext_state.insert(name.to_string(), state.to_string());
        self.push("extensions", json!({"name": name, "state": state}));
    }

    fn clear_extension_ui(&mut self, name: &str) {
        let cancelled: Vec<_> = self
            .lives
            .values_mut()
            .flat_map(|live| live.cancel_extension_asks(name, None))
            .collect();
        for row in cancelled {
            self.push("asks", row);
        }
        for labels in self.labels.values_mut() {
            labels.retain(|label| label.get("extension").and_then(Value::as_str) != Some(name));
        }
        self.labels.retain(|_, labels| !labels.is_empty());
    }

    fn view_token_ok(&self, params: &Value) -> bool {
        let Some(view) = self.view(params) else {
            return false;
        };
        let token = params["token"].as_str().unwrap_or_default();
        matches_secret(token, &view.token)
    }

    /// Called after log recovery, before any pane can produce a prompt.
    pub fn resume_blocks(&mut self, index: Rc<Index>) {
        let last = index.last_block_id();
        self.block_ids.resume_after(last);
        self.previous = Some((index, last));
    }

    pub fn process_exited(&mut self, pane: &str) {
        let had = if let Some(live) = self.lives.get_mut(pane) {
            let had = live.agent_pair().is_some();
            live.close_pane();
            had
        } else {
            false
        };
        if had {
            self.push("occupants", json!({"pane": pane, "agent": Value::Null}));
        }
        self.close_questions(pane);
        self.layout.close(pane);
        self.advance_primary(pane);
    }

    /// One OSC 7701 body from this pane. A bad token, name, or state changes nothing.
    pub fn note_report(&mut self, pane: &str, body: &[u8]) {
        let Some(live) = self.lives.get_mut(pane) else {
            return;
        };
        let before = live.agent_pair();
        let state = crate::report::parse(body).map(|(_, _, state)| state.to_string());
        if let Some(name) = live.apply_report(body) {
            self.layout.remember(pane, &name, now_seconds());
            let after = live.agent_pair();
            match self.front.get(pane) {
                Some(front) => self.agent_front.insert(pane.to_string(), *front),
                None => self.agent_front.remove(pane),
            };
            self.note_agent(pane, before, after);
            // The PermissionRequest report is `blocked` and may arrive after the question.
            if state.as_deref() != Some("blocked") {
                self.close_questions(pane);
            }
        }
    }

    /// A person's answer makes a `blocked` report stale, and no agent says it was answered.
    fn note_answer(&mut self, pane: &str, answer: bool) {
        let Some(live) = self.lives.get_mut(pane).filter(|_| answer) else {
            return;
        };
        let before = live.agent_pair();
        live.unblock_agent();
        let after = live.agent_pair();
        self.note_agent(pane, before, after);
    }

    fn note_agent(
        &mut self,
        pane: &str,
        before: Option<(String, String)>,
        after: Option<(String, String)>,
    ) {
        if before == after {
            return;
        }
        self.push(
            "occupants",
            json!({"pane": pane, "agent": self.lives[pane].agent_json()}),
        );
        if let Some((name, state)) = after {
            if matches!(state.as_str(), "blocked" | "background" | "done")
                && before.is_none_or(|(_, previous)| previous != state)
            {
                self.push(
                    "notifications",
                    json!({"kind":"agent", "pane":pane, "name":name, "state":state}),
                );
            }
        }
    }

    fn advance_primary(&mut self, pane: &str) {
        if self.primary == pane {
            self.primary = first_open(&self.layout).unwrap_or_default();
            if !self.primary.is_empty() {
                self.push("layout", json!({"kind":"primary","pane":self.primary}));
            }
        }
        for view in &mut self.views {
            if view.shown.as_deref() == Some(pane) {
                view.show(&self.primary);
                view.notices.push(json!({"kind":"pane_gone","pane":pane}));
            }
        }
    }

    /// The emulator of a pane the main loop just started (M35).
    pub fn note_emulator(
        &mut self,
        pane: &str,
        screen: std::sync::Arc<std::sync::Mutex<crate::Screen>>,
    ) {
        self.screens.insert(pane.to_string(), screen);
        self.paint_look(pane);
    }

    fn paint_look(&self, pane: &str) {
        let Some(screen) = self.screens.get(pane) else {
            return;
        };
        screen
            .lock()
            .expect("screen")
            .set_colors(self.look.colors.as_ref());
    }

    /// True once after `look.set`.
    pub fn take_repaint(&mut self) -> bool {
        std::mem::take(&mut self.repaint)
    }

    /// The pane's M33 state, read from its emulator by the main loop.
    pub fn note_vt(&mut self, pane: &str, state: crate::VtState) {
        if let Some(live) = self.lives.get_mut(pane) {
            live.set_bracketed(state.bracketed);
        }
        self.vt.insert(pane.to_string(), state);
    }

    /// `view.click { client, token, row, col }` on the text pane. At the prompt, with
    /// `click_events=1`, it moves the shell's cursor along its row with arrow keys,
    /// through the same path as a key, so invariant 1 and the lease apply (M34).
    fn click_view(
        &mut self,
        id: &Value,
        params: &Value,
        alt: bool,
        mouse: bool,
    ) -> (String, Vec<u8>) {
        let at = |key: &str| params.get(key).and_then(Value::as_u64);
        let (Some(row), Some(col)) = (at("row"), at("col")) else {
            return (rpc_error(id, "Rejected"), Vec::new());
        };
        let pane = self
            .view_pane(params, self.keyboard().unwrap_or(&self.primary))
            .to_owned();
        let (alt, mouse) = self.screen_flags(&pane, alt, mouse);
        let state = self.vt.get(&pane).cloned().unwrap_or_default();
        let Some(live) = self.lives.get(&pane) else {
            return (rpc_error(id, "UnknownPane"), Vec::new());
        };
        let nothing = (rpc_ok(id, json!({"moved": 0})), Vec::new());
        if !live.click_events() || !live.editor_open(alt, mouse) || row != u64::from(state.cursor.0)
        {
            return nothing;
        }
        // ponytail: text still in the editor is flushed to the shell with the arrows,
        // so it counts as on one row after the cursor. A wrapped prompt line is not followed.
        let from =
            i64::from(state.cursor.1) + i64::try_from(live.pending().chars().count()).unwrap_or(0);
        let delta = i64::try_from(col).unwrap_or(i64::MAX) - from;
        if delta == 0 {
            return nothing;
        }
        let lead = if state.app_cursor { "\x1bO" } else { "\x1b[" };
        let arrow = format!("{lead}{}", if delta > 0 { 'C' } else { 'D' });
        let keys = arrow.repeat(usize::try_from(delta.unsigned_abs()).unwrap_or(0));
        let bytes = self.handle_key_on(&pane, &keys, alt, mouse);
        if bytes.is_empty() {
            return nothing;
        }
        self.staged_pane = Some(pane);
        (rpc_ok(id, json!({"moved": delta.unsigned_abs()})), bytes)
    }

    /// `view.wheel { row, col, lines }` turns the wheel over the shown pane's program.
    /// It writes nothing when the program does not take the wheel or another client
    /// holds the lease.
    fn wheel_view(&mut self, id: &Value, params: &Value) -> (String, Vec<u8>) {
        let lines = params["lines"].as_i64().and_then(|n| i32::try_from(n).ok());
        let Some(lines) = lines else {
            return (rpc_error(id, "Rejected"), Vec::new());
        };
        self.point_view(id, params, |screen, row, col| screen.wheel(lines, row, col))
    }

    /// `view.mouse { row, col, action, button, ctrl?, alt? }` presses, drags or releases a
    /// button over the shown pane's program. It writes nothing when the program did not ask
    /// for that event or another client holds the lease.
    fn mouse_view(&mut self, id: &Value, params: &Value) -> (String, Vec<u8>) {
        let action = match params["action"].as_str() {
            Some("press") => MouseAction::Press,
            Some("move") => MouseAction::Move,
            Some("release") => MouseAction::Release,
            _ => return (rpc_error(id, "Rejected"), Vec::new()),
        };
        let button = match params["button"].as_str() {
            Some("left") => MouseButton::Left,
            Some("middle") => MouseButton::Middle,
            Some("right") => MouseButton::Right,
            _ => return (rpc_error(id, "Rejected"), Vec::new()),
        };
        let event = Mouse {
            action,
            button,
            ctrl: params["ctrl"] == true,
            alt: params["alt"] == true,
        };
        let left = matches!(button, MouseButton::Left);
        let (response, bytes) =
            self.point_view(id, params, |screen, row, col| screen.mouse(event, row, col));
        if let Some(pane) = self.staged_pane.clone().filter(|_| !bytes.is_empty()) {
            // A left click may pick a choice, so it answers as Enter does. A drag does not.
            let at = Some((pane.clone(), params["row"].clone(), params["col"].clone()));
            match action {
                MouseAction::Press => self.left_press = at.filter(|_| left),
                MouseAction::Move if self.left_press != at => self.left_press = None,
                MouseAction::Move => {}
                MouseAction::Release => {
                    let click = left && self.left_press.take() == at;
                    self.note_answer(&pane, click);
                }
            }
        }
        (response, bytes)
    }

    /// Writes what `bytes` gives for the cell at `row` and `col` to the shown pane's program.
    fn point_view(
        &mut self,
        id: &Value,
        params: &Value,
        bytes: impl FnOnce(&Screen, u16, u16) -> Vec<u8>,
    ) -> (String, Vec<u8>) {
        let at = |key: &str| params[key].as_u64().and_then(|n| u16::try_from(n).ok());
        let (Some(row), Some(col)) = (at("row"), at("col")) else {
            return (rpc_error(id, "Rejected"), Vec::new());
        };
        let pane = self
            .view_pane(params, self.keyboard().unwrap_or(&self.primary))
            .to_owned();
        let (Some(live), Some(screen)) = (self.lives.get(&pane), self.screens.get(&pane)) else {
            return (rpc_error(id, "UnknownPane"), Vec::new());
        };
        let bytes = if live.can_write() {
            bytes(&screen.lock().expect("screen"), row, col)
        } else {
            Vec::new()
        };
        self.staged_pane = Some(pane);
        (rpc_ok(id, json!({"wrote": bytes.len()})), bytes)
    }

    /// A pane's last OSC 7 directory, for a new pane that names no `cwd` (M34).
    fn last_cwd(&self, pane: &str) -> Option<PathBuf> {
        self.lives
            .get(pane)
            .and_then(Live::cwd)
            .map(PathBuf::from)
            .filter(|dir| dir.is_dir())
    }

    /// The appearance of the focused native client (M33).
    pub fn owner_appearance(&self) -> Option<bool> {
        self.views
            .iter()
            .find(|view| view.focused)
            .and_then(|view| view.appearance)
    }

    /// A closed pane passes an empty table, which frees its entries here too.
    pub fn note_images(&mut self, pane: &str, images: Vec<crate::kitty::Image>) {
        if images.is_empty() {
            self.images.remove(pane);
        } else {
            self.images.insert(pane.to_string(), images);
        }
    }

    pub fn note_front(&mut self, pane: &str, front: Option<(i32, u64)>) {
        match front {
            Some(front) => self.front.insert(pane.to_string(), front),
            None => self.front.remove(pane),
        };
    }

    pub fn note_secret(&mut self, pane: &str, on: bool) {
        if on {
            self.secret.insert(pane.to_string());
        } else {
            self.secret.remove(pane);
        }
    }

    pub fn record(&self, id: &str) -> Option<Record> {
        self.layout.record(id)
    }

    pub fn mark_aborted(&mut self, id: &str) {
        self.layout.mark_aborted(id);
        self.advance_primary(id);
    }

    pub fn save_scrollback(&mut self, root: &Path) -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut saved = HashMap::new();
        for id in self.open_ids() {
            let mut nav = self.restored.remove(&id).unwrap_or_default();
            if let Some(screen) = self.screens.get(&id) {
                nav.append(screen.lock().expect("screen").primary_history(true));
            }
            nav.trim();
            saved.insert(id, nav);
        }
        let path = root.join("scrollback.json");
        if saved.is_empty() {
            if path.exists() {
                std::fs::remove_file(path)?;
            }
            return Ok(());
        }
        let temp = root.join(format!("scrollback.{}.tmp", std::process::id()));
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temp)?;
        let result = (|| {
            file.write_all(&serde_json::to_vec(&saved)?)?;
            file.sync_all()?;
            std::fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }

    pub fn save_shutdown(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, self.layout.serialize_layout(Some(now_seconds())))
    }

    /// Writes `layout.json` when the tree changed since the last write (M36).
    pub fn save_layout(&mut self, path: &Path) {
        let body = self.layout.to_json();
        if body != self.saved_layout && std::fs::write(path, &body).is_ok() {
            self.saved_layout = body;
        }
    }

    pub fn set_account(&mut self, account: &str) {
        self.account = Some(account.to_string());
        for live in self.lives.values_mut() {
            live.set_account(account);
        }
    }

    fn insert_live(&mut self, id: String) {
        let mut live = Live::with_ids(self.block_ids.clone());
        if let Some(account) = self.account.clone() {
            live.set_account(&account);
        }
        self.lives.insert(id, live);
    }

    pub fn primary(&self) -> &str {
        &self.primary
    }

    /// A client left. Panes stay up and no child is signaled.
    pub fn disconnect_client(&mut self) {
        for live in self.lives.values_mut() {
            live.drop_client();
        }
    }

    pub fn workspace(&self) -> &str {
        self.layout.workspace()
    }

    pub fn keyboard(&self) -> Option<&str> {
        self.layout.keyboard()
    }

    pub fn spawn_env(&self) -> HashMap<String, String> {
        self.layout.spawn_env(&self.primary)
    }

    /// The env for a shell start. Each start gets a fresh nonce for `633;E` (M34)
    /// and a fresh report token for `ptyra report` (M44).
    pub fn spawn_env_for(&mut self, pane: &str) -> HashMap<String, String> {
        let mut env = self.layout.spawn_env(pane);
        if let Some(nonce) = crate::random_hex(16) {
            if let Some(live) = self.lives.get_mut(pane) {
                live.set_nonce(&nonce);
            }
            env.insert("PTYRA_NONCE".to_string(), nonce);
        }
        if let Some(prompt) = self.look.prompt_env() {
            if let Some(record) = self.layout.record(pane) {
                let shell = record
                    .shell
                    .clone()
                    .filter(|shell| !shell.is_empty())
                    .or_else(|| std::env::var("SHELL").ok())
                    .unwrap_or_default();
                if record.ssh.is_none() && shell.ends_with("zsh") {
                    env.insert("PTYRA_PROMPT".to_string(), prompt);
                }
            }
        }
        if let Some(token) = crate::random_hex(16) {
            if let Some(live) = self.lives.get_mut(pane) {
                live.set_report_token(&token);
            }
            env.insert("PTYRA_REPORT".to_string(), token);
            for (name, value) in crate::report::agent_env() {
                env.insert(name.to_string(), value);
            }
        }
        if self
            .layout
            .record(pane)
            .is_some_and(|record| record.ssh.is_none())
        {
            if let Ok(exe) = std::env::current_exe() {
                env.insert("PTYRA_HOOK".to_string(), exe.to_string_lossy().into_owned());
            }
        }
        env
    }

    pub fn open_ids(&self) -> Vec<String> {
        self.layout
            .pane_infos()
            .into_iter()
            .filter(|pane| !pane.ended)
            .map(|pane| pane.id)
            .collect()
    }

    pub fn write_target(&self) -> String {
        self.staged_pane
            .clone()
            .unwrap_or_else(|| self.primary.clone())
    }

    /// Returns keys to write to `pane`: see `Live::feed`.
    pub fn feed(&mut self, pane: &str, bytes: &[u8]) -> Vec<u8> {
        if let Some(text) = osc52_text(bytes) {
            if let Some(view) = self.views.iter_mut().find(|view| view.focused) {
                view.clipboard = Some(text);
            }
        }
        let mut moved = false;
        let (changed, typed, before, after) = {
            let Some(live) = self.lives.get_mut(pane) else {
                return Vec::new();
            };
            let before = (live.agent_pair(), live.host(), live.cwd());
            let (changed, typed) = live.feed_changes(bytes);
            let after = (live.agent_pair(), live.host(), live.cwd());
            if (&before.1, &before.2) != (&after.1, &after.2) {
                self.layout.locate(pane, after.1.clone(), after.2.clone());
                moved = true;
            }
            (changed, typed, before.0, after.0)
        };
        if let Some(row) = self
            .lives
            .get_mut(pane)
            .and_then(|live| live.offer_resume(pane))
        {
            self.note_call(pane, "ask.open", &rpc_ok(&Value::Null, row));
        }
        if moved {
            self.broadcast_layout();
        }
        let cleared = before.is_some() && after.is_none();
        self.note_agent(pane, before, after);
        if cleared {
            self.close_questions(pane);
        }
        for row in changed {
            let failed = row.get("state").and_then(|state| state.as_str()) == Some("finished")
                && row
                    .get("exit_code")
                    .and_then(|code| code.as_i64())
                    .is_some_and(|code| code != 0);
            if failed {
                self.note_failure(pane, &row);
            }
            self.push("blocks", row);
        }
        typed
    }

    pub fn note_screen(&mut self, pane: &str, text: &str) {
        if let Some(live) = self.lives.get_mut(pane) {
            live.note_screen(text);
        }
    }

    /// Primary-screen text for this pane. Alternate-screen redraws are not kept.
    pub fn note_primary(&mut self, pane: &str, text: &str, alt: bool) {
        if alt || text.trim().is_empty() {
            return;
        }
        let log = self.primary_log.entry(pane.to_string()).or_default();
        // Only the screen just added is compared: searching the whole log on every
        // pass was quadratic in a flood (M36).
        if log
            .trim_end_matches('\n')
            .ends_with(text.trim_end_matches('\n'))
        {
            return;
        }
        log.push_str(text);
        if !text.ends_with('\n') {
            log.push('\n');
        }
        // Capped like a scrollback: past the cap, the older half goes.
        if log.len() > PRIMARY_LOG_CAP {
            let mut cut = log.len() - PRIMARY_LOG_CAP / 2;
            while !log.is_char_boundary(cut) {
                cut += 1;
            }
            log.drain(..cut);
        }
    }

    /// One pane's screen flags. An alternate screen while running marks its block fullscreen.
    pub fn note_flags(&mut self, pane: &str, alt: bool, mouse: bool) {
        self.flags.insert(pane.to_string(), (alt, mouse));
        if let Some(live) = self.lives.get_mut(pane) {
            live.note_fullscreen(alt);
        }
    }

    pub fn handle_key(&mut self, text: &str, alt: bool, mouse: bool) -> Vec<u8> {
        let primary = self.primary.clone();
        self.handle_key_on(&primary, text, alt, mouse)
    }

    pub fn handle_key_on(&mut self, pane: &str, text: &str, alt: bool, mouse: bool) -> Vec<u8> {
        self.lives
            .get_mut(pane)
            .map(|live| live.handle_key(text, alt, mouse))
            .unwrap_or_default()
    }

    pub fn pending_on(&self, pane: &str) -> String {
        self.lives
            .get(pane)
            .map(|live| live.pending().to_string())
            .unwrap_or_default()
    }

    pub fn quiet_for(&mut self, pane: &str, age: Duration) {
        if let Some(live) = self.lives.get_mut(pane) {
            live.quiet_for(age);
        }
    }

    fn status_for(&self, pane: &str, alt: bool, mouse: bool) -> String {
        let (alt, mouse) = self.screen_flags(pane, alt, mouse);
        self.lives
            .get(pane)
            .map(|live| live.status(alt, mouse))
            .unwrap_or_else(|| "raw".to_string())
    }

    pub fn status(&self, alt: bool, mouse: bool) -> String {
        self.status_for(&self.primary, alt, mouse)
    }

    pub fn blocks(&self, pane: &str) -> Vec<Value> {
        self.lives
            .get(pane)
            .and_then(|live| live.listed(None, None).ok())
            .unwrap_or_default()
    }

    pub fn take_dirty_blocks(&mut self, pane: &str) -> Vec<Value> {
        self.lives
            .get_mut(pane)
            .map(Live::take_dirty_blocks)
            .unwrap_or_default()
    }

    pub fn history(&self, limit: usize) -> Vec<String> {
        self.lives
            .get(&self.primary)
            .map(|live| live.history(limit))
            .unwrap_or_default()
    }

    pub fn take_staged(&mut self) -> Vec<u8> {
        let pane = self
            .staged_pane
            .clone()
            .unwrap_or_else(|| self.primary.clone());
        self.lives
            .get_mut(&pane)
            .map(|live| live.take_staged())
            .unwrap_or_default()
    }

    pub(crate) fn grid_pane(&self, id: &str, token: Option<&str>) -> Option<&str> {
        let view = self.views.iter().find(|view| view.id == id)?;
        if token.is_some_and(|token| !matches_secret(token, &view.token)) {
            return None;
        }
        Some(view.shown.as_deref().unwrap_or(&self.primary))
    }

    fn view_pane<'a>(&'a self, params: &Value, default: &'a str) -> &'a str {
        self.view(params)
            .and_then(|v| v.shown.as_deref())
            .unwrap_or(default)
    }

    fn show_view(&mut self, id: &Value, params: &Value) -> String {
        let pane = params["pane"].as_str().unwrap_or_default();
        if !self
            .layout
            .record(pane)
            .is_some_and(|p| !p.ended && !p.aborted)
        {
            return rpc_error(id, "UnknownPane");
        }
        self.view_mut(params)
            .expect("authenticated view")
            .show(pane);
        rpc_ok(id, json!({"pane":pane}))
    }

    fn view_call(&mut self, id: &Value, method: &str, params: &Value) -> Option<String> {
        match method {
            "view.focus" => {
                for view in &mut self.views {
                    view.focused = params["client"] == view.id;
                }
                Some(rpc_ok(id, json!({"focused": true})))
            }
            "view.show" => Some(self.show_view(id, params)),
            "view.image" => Some(self.image_view(id, params)),
            "view.scroll" => Some(self.scroll_view(id, params)),
            "view.select" => Some(self.select_view(id, params)),
            "view.copy" => Some(self.copy_view(id, params)),
            "view.search" => Some(self.search_view(id, params)),
            "view.look" => Some(self.look_view(id, params)),
            "view.appearance" => Some(self.appearance_view(id, params)),
            "view.jump" => Some(self.jump_view(id, params)),
            "view.inspect" => Some(self.inspect_view(id, params)),
            _ => None,
        }
    }

    pub fn view_secret(&self) -> &str {
        &self.view_secret
    }

    fn attach_view(
        &mut self,
        id: &Value,
        params: &Value,
        outside: impl FnOnce() -> bool,
    ) -> String {
        if !matches_secret(
            params["secret"].as_str().unwrap_or_default(),
            &self.view_secret,
        ) {
            return rpc_error(id, "Rejected");
        }
        if !outside() {
            return json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"Rejected","data":"pane_origin"}}).to_string();
        }
        let cap = |name: &str| {
            params
                .get("caps")
                .and_then(|caps| caps.as_array())
                .is_some_and(|caps| caps.iter().any(|cap| cap.as_str() == Some(name)))
        };
        let (images, kitty) = (cap("images"), cap("kitty"));
        let appearance = match appearance_param(params) {
            Ok(appearance) => appearance,
            Err(message) => return rpc_error(id, message),
        };
        let Ok(token) = credential() else {
            return rpc_error(id, "Rejected");
        };
        let name = format!("v{}", self.next_view);
        self.next_view += 1;
        let focused = !self.views.iter().any(|view| view.focused);
        self.views.push(View {
            shown: None,
            token: token.clone(),
            principal: self.account.as_deref().unwrap_or("native").to_owned(),
            id: name.clone(),
            scroll: 0,
            navigation: None,
            selection: None,
            clipboard: None,
            focused,
            notices: Vec::new(),
            seen_names: Vec::new(),
            badge_seen: false,
            badge_failed: false,
            images,
            kitty,
            appearance,
        });
        let caps: Vec<&str> = [("images", images), ("kitty", kitty)]
            .into_iter()
            .filter_map(|(name, on)| on.then_some(name))
            .collect();
        rpc_ok(
            id,
            json!({"id": name, "token": token, "focused": focused, "caps_accepted": caps}),
        )
    }

    /// `view.inspect { client, row, col }`: the text pane's cell there and its last
    /// control sequences (M35). It writes nothing.
    fn inspect_view(&self, id: &Value, params: &Value) -> String {
        let at = |key: &str| {
            params
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|n| u16::try_from(n).ok())
        };
        let (Some(_), Some(row), Some(col)) = (self.view(params), at("row"), at("col")) else {
            return rpc_error(id, "Rejected");
        };
        let Some(screen) = self.screens.get(self.view_pane(params, &self.primary)) else {
            return rpc_error(id, "UnknownPane");
        };
        let screen = screen.lock().expect("screen");
        let cell = screen.cell(row, col);
        let color = |color: crate::frame::Color| match color {
            crate::frame::Color::Default => "default".to_string(),
            crate::frame::Color::Indexed(index) => format!("palette {index}"),
            crate::frame::Color::Rgb(red, green, blue) => {
                format!("#{red:02x}{green:02x}{blue:02x}")
            }
        };
        let attrs = &cell.attrs;
        rpc_ok(
            id,
            json!({
                "cell": {
                    "row": row, "col": col, "text": cell.text, "width": cell.width,
                    "bold": attrs.bold, "dim": attrs.dim, "italic": attrs.italic,
                    "strike": attrs.strike, "blink": attrs.blink, "inverse": attrs.inverse,
                    "hidden": attrs.hidden, "underline": cell.underline,
                    "underline_color": color(cell.underline_color),
                    "fg": color(cell.fg), "bg": color(cell.bg), "link": cell.link,
                },
                "sequences": screen.sequences(),
            }),
        )
    }

    /// The server's default colors for the focused view's appearance (M35).
    fn default_colors(&self) -> Value {
        if let Some(colors) = &self.look.colors {
            json!({"fg": colors.foreground, "bg": colors.background})
        } else if self.owner_appearance() == Some(false) {
            json!({"fg": "#1c1c1c", "bg": "#f7f7f7"})
        } else {
            json!({"fg": "#d8d8d8", "bg": "#1c1c1c"})
        }
    }

    /// `view.jump { client, to }` moves that client's scroll to the previous or next
    /// prompt of the text pane. Scroll 0 is the live screen. It writes nothing (M34).
    // ponytail: a prompt at output offset 0 reads as the live screen.
    fn jump_view(&mut self, id: &Value, params: &Value) -> String {
        let to = params.get("to").and_then(Value::as_str).unwrap_or("");
        if let Some(nav) = self.view_mut(params).and_then(|v| v.navigation.as_mut()) {
            nav.top = match to {
                "previous" => nav
                    .prompts
                    .iter()
                    .rev()
                    .copied()
                    .find(|&r| r < nav.top)
                    .unwrap_or(0),
                "next" => nav
                    .prompts
                    .iter()
                    .copied()
                    .find(|&r| r > nav.top)
                    .unwrap_or(nav.bottom()),
                _ => return rpc_error(id, "Rejected"),
            };
            return rpc_ok(id, nav.page());
        }
        let offsets = self
            .lives
            .get(self.view_pane(params, &self.primary))
            .map(Live::prompt_offsets)
            .unwrap_or_default();
        let Some(view) = self.view_mut(params) else {
            return rpc_error(id, "Rejected");
        };
        let now = view.scroll;
        let target = match to {
            "previous" => offsets
                .iter()
                .rev()
                .find(|offset| now == 0 || **offset < now)
                .copied()
                .unwrap_or(now),
            "next" if now == 0 => 0,
            "next" => offsets
                .iter()
                .find(|offset| **offset > now)
                .copied()
                .unwrap_or(0),
            _ => return rpc_error(id, "Rejected"),
        };
        view.scroll = target;
        let client = view.id.clone();
        rpc_ok(id, json!({"client": client, "scroll": target}))
    }

    /// True once after a chat paste, so the write is marked `chat` in the log.
    pub fn take_chat_mark(&mut self) -> bool {
        std::mem::take(&mut self.chat_mark)
    }

    pub fn chat_enter_at(&self) -> Option<Instant> {
        self.chat_enters.iter().map(|(_, at)| *at).min()
    }

    /// Panes whose paste is due its Enter. A pane whose agent has since left gets none.
    pub fn due_chat_enters(&mut self) -> Vec<String> {
        let now = Instant::now();
        let (due, later) = std::mem::take(&mut self.chat_enters)
            .into_iter()
            .partition(|(_, at)| *at <= now);
        self.chat_enters = later;
        let due: Vec<(String, Instant)> = due;
        let ready: Vec<String> = due
            .into_iter()
            .map(|(pane, _)| pane)
            .filter(|pane| self.chat_state(pane).is_ok())
            .collect();
        for pane in &ready {
            if let Some(live) = self.lives.get_mut(pane) {
                live.note_chat();
            }
        }
        ready
    }

    /// Whether an idle agent reads this pane's terminal, or the refusal to give.
    fn chat_state(&self, pane: &str) -> Result<(), &'static str> {
        let live = self.lives.get(pane).ok_or("Rejected")?;
        // An agent that was killed reports nothing, so its last report may outlive it. What
        // reads the terminal must still be the very process that did at that report.
        let front = self.front.get(pane);
        if !live.command_running() || front.is_none() || front != self.agent_front.get(pane) {
            return Err("NoAgent");
        }
        match live.agent_pair().as_ref().map(|(_, state)| state.as_str()) {
            Some("idle") | Some("done") => Ok(()),
            Some("working") | Some("background") => Err("Busy"),
            Some("blocked") => Err("Asking"),
            _ => Err("NoAgent"),
        }
    }

    fn agent_send_ok(&self) -> bool {
        self.origin_fd3
            .as_deref()
            .is_some_and(|name| self.chat_ext_ok(name))
    }

    /// `pane.remote { pane, to, client, token }`: a view picks the pane's chat, or null for off.
    fn set_pane_remote(&mut self, id: &Value, params: &Value) -> String {
        let pane = params.get("pane").and_then(Value::as_str).unwrap_or("");
        let to = match params.get("to") {
            Some(Value::Null) => None,
            Some(Value::String(name)) if chat_name_ok(name) => Some(name.as_str()),
            _ => return rpc_error(id, "Rejected"),
        };
        if let Some(name) = to {
            let ext = name.split('/').next().unwrap_or("");
            if !self.chat_ext_ok(ext) {
                return rpc_error(id, "Rejected");
            }
        }
        let before = self.layout.remote(pane).map(str::to_string);
        if !self.layout.set_remote(pane, to) {
            return rpc_error(id, "Rejected");
        }
        if before.as_deref() != to {
            self.close_questions(pane);
            self.events
                .retain(|e| e.kind != "agents" || e.body["pane"].as_str() != Some(pane));
        }
        let layout = self.broadcast_layout();
        rpc_ok(id, json!({"pane": pane, "to": to, "layout": layout}))
    }

    fn chat_ext_ok(&self, name: &str) -> bool {
        self.extension_enabled(name)
            && crate::extensions::read_manifest(&crate::extensions::installed_dir(
                &self.state_dir,
                name,
            ))
            .is_ok_and(|manifest| manifest.agent_send)
    }

    fn chat_to<'a>(&self, params: &'a Value) -> Option<&'a str> {
        let to = params.get("to").and_then(Value::as_str)?;
        let ext = self.origin_fd3.as_deref()?;
        chat_belongs(to, ext).then_some(to)
    }

    /// `agent.send { pane, text, to }`: type one message into an idle agent, or write nothing.
    fn agent_send(&mut self, id: &Value, params: &Value) -> (String, Vec<u8>) {
        if !self.agent_send_ok() {
            return (rpc_error(id, "Rejected"), Vec::new());
        }
        let Some(to) = self.chat_to(params) else {
            return (rpc_error(id, "Rejected"), Vec::new());
        };
        let pane = params.get("pane").and_then(Value::as_str).unwrap_or("");
        let text = params.get("text").and_then(Value::as_str).unwrap_or("");
        let Some(cleaned) = crate::report::message_text(text) else {
            return (rpc_error(id, "Text"), Vec::new());
        };
        if !self.lives.contains_key(pane) {
            return (rpc_error(id, "Rejected"), Vec::new());
        }
        if self.layout.remote(pane) != Some(to) {
            return (rpc_error(id, "Off"), Vec::new());
        }
        let secret = self.secret.contains(pane);
        if let Err(refusal) = self.chat_state(pane) {
            return (rpc_error(id, refusal), Vec::new());
        }
        if self.chat_enters.iter().any(|(waiting, _)| waiting == pane) {
            return (rpc_error(id, "Busy"), Vec::new());
        }
        let live = &self.lives[pane];
        if live.lease_held() || live.asking() || secret {
            return (rpc_error(id, "Held"), Vec::new());
        }
        if live.typed() {
            return (rpc_error(id, "Typing"), Vec::new());
        }
        let mut bytes = b"\x1b[200~".to_vec();
        bytes.extend(cleaned.as_bytes());
        bytes.extend(b"\x1b[201~");
        self.staged_pane = Some(pane.to_string());
        self.chat_mark = true;
        // Claude Code can drop an Enter that arrives in the same read as the paste.
        let at = Instant::now() + Duration::from_millis(300);
        self.chat_enters.push((pane.to_string(), at));
        (rpc_ok(id, json!({"sent": true})), bytes)
    }

    fn pane_for_token(&self, token: &str) -> Option<String> {
        if token.is_empty() {
            return None;
        }
        self.lives
            .iter()
            .find_map(|(pane, live)| (live.report_token() == Some(token)).then(|| pane.clone()))
    }

    fn close_questions(&mut self, pane: &str) {
        for question in &mut self.questions {
            if question.pane == pane && question.decision.is_none() {
                question.decision = Some("closed".into());
            }
        }
    }

    fn expire_questions(&mut self) {
        for question in &mut self.questions {
            if question.decision.is_none() && question.opened.elapsed() >= Duration::from_secs(600)
            {
                question.decision = Some("closed".into());
            }
        }
    }

    /// `agent.event { token, kind, tool?, text }`: a hook hands over a reply or question.
    fn agent_event(&mut self, id: &Value, params: &Value) -> String {
        let token = params.get("token").and_then(Value::as_str).unwrap_or("");
        let Some(pane) = self.pane_for_token(token) else {
            return rpc_error(id, "Rejected");
        };
        let kind = params.get("kind").and_then(Value::as_str).unwrap_or("");
        if !matches!(kind, "reply" | "question" | "alert") {
            return rpc_error(id, "Rejected");
        }
        let raw = params.get("text").and_then(Value::as_str).unwrap_or("");
        if kind == "reply" {
            if let Some(live) = self.lives.get_mut(&pane) {
                live.hold_reply(raw);
            }
        }
        let Some(to) = self.layout.remote(&pane).map(str::to_string) else {
            return rpc_ok(id, json!({"id": Value::Null}));
        };
        let text = params
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(12_000)
            .collect::<String>();
        if kind == "reply" && text.is_empty() {
            return rpc_ok(id, json!({"id": Value::Null}));
        }
        let tool = params
            .get("tool")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(12_000)
            .collect::<String>();
        let Some(event_id) = crate::random_hex(8) else {
            return rpc_error(id, "Rejected");
        };
        if kind == "question" {
            self.close_questions(&pane);
            // A hook gives up after 10 minutes, so an older question has no reader.
            self.questions
                .retain(|question| question.opened.elapsed() < Duration::from_secs(660));
            self.questions.push(ChatQuestion {
                id: event_id.clone(),
                pane: pane.clone(),
                to: to.clone(),
                decision: None,
                opened: Instant::now(),
            });
        }
        let name = self
            .lives
            .get(&pane)
            .and_then(|live| live.agent_pair())
            .map(|(name, _)| name)
            .unwrap_or_default();
        let mut body = json!({
            "kind": kind,
            "id": event_id,
            "pane": pane,
            "name": name,
            "text": text,
            "to": to
        });
        if !tool.is_empty() {
            body["tool"] = json!(tool);
        }
        self.push("agents", body);
        // Replies can be long and private: keep only the latest in memory.
        let kept = self.events.iter().filter(|e| e.kind == "agents").count();
        if kept > 64 {
            let oldest = self.events.iter().position(|e| e.kind == "agents");
            self.events.remove(oldest.expect("an agents event"));
        }
        rpc_ok(id, json!({"id": event_id}))
    }

    /// `agent.decision { token, id }`: null, allow, deny, or closed.
    fn agent_decision(&mut self, id: &Value, params: &Value) -> String {
        self.expire_questions();
        let token = params.get("token").and_then(Value::as_str).unwrap_or("");
        let Some(pane) = self.pane_for_token(token) else {
            return rpc_error(id, "Rejected");
        };
        let wanted = params.get("id").and_then(Value::as_str).unwrap_or("");
        let Some(question) = self.questions.iter().find(|question| question.id == wanted) else {
            return rpc_ok(id, json!({"decision": "closed"}));
        };
        if question.pane != pane {
            return rpc_error(id, "Rejected");
        }
        match question.decision.as_deref() {
            None => rpc_ok(id, json!({"decision": Value::Null})),
            Some(decision) => rpc_ok(id, json!({"decision": decision})),
        }
    }

    /// `agent.decide { id, allow, to }`: the first answer counts.
    fn agent_decide(&mut self, id: &Value, params: &Value) -> String {
        if !self.agent_send_ok() {
            return rpc_error(id, "Rejected");
        }
        let Some(to) = self.chat_to(params) else {
            return rpc_error(id, "Rejected");
        };
        self.expire_questions();
        let wanted = params.get("id").and_then(Value::as_str).unwrap_or("");
        let allow = params
            .get("allow")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let Some(at) = self.questions.iter().position(|question| {
            question.id == wanted
                && question.decision.is_none()
                && question.to == to
                && self.layout.remote(&question.pane) == Some(to)
        }) else {
            return rpc_error(id, "Rejected");
        };
        let question = &mut self.questions[at];
        question.decision = Some(if allow { "allow" } else { "deny" }.into());
        let pane = question.pane.clone();
        self.note_answer(&pane, true);
        rpc_ok(id, json!({"pane": pane}))
    }

    /// `look.set { client, token, look }`: save the look and recolor every open pane.
    fn set_look(&mut self, id: &Value, params: &Value) -> String {
        let look: crate::look::Look =
            match serde_json::from_value::<crate::look::Look>(params["look"].clone()) {
                Ok(look) if look.validate() => look,
                _ => return rpc_error(id, "Invalid look"),
            };
        if look.save(&self.state_dir).is_err() {
            return rpc_error(id, "Rejected");
        }
        self.look = look.clone();
        for pane in self.screens.keys() {
            self.paint_look(pane);
        }
        self.repaint = true;
        rpc_ok(id, json!(look))
    }

    /// `view.appearance { client, token, appearance }`: `light` or `dark`.
    fn appearance_view(&mut self, id: &Value, params: &Value) -> String {
        let appearance = match appearance_param(params) {
            Ok(Some(appearance)) => appearance,
            Ok(None) => return rpc_error(id, "Rejected"),
            Err(message) => return rpc_error(id, message),
        };
        let Some(view) = self.view_mut(params) else {
            return rpc_error(id, "Rejected");
        };
        view.appearance = Some(appearance);
        rpc_ok(
            id,
            json!({"appearance": if appearance { "dark" } else { "light" }}),
        )
    }

    /// One image's bytes, for a client that accepted `images`.
    fn image_view(&self, id: &Value, params: &Value) -> String {
        let accepted = self.view(params).is_some_and(|view| view.images);
        let wanted = params.get("id").and_then(|id| id.as_u64());
        let pane = params.get("pane").and_then(|pane| pane.as_str());
        let found = self
            .images
            .iter()
            .filter(|(id, _)| pane.is_none_or(|pane| pane == id.as_str()))
            .flat_map(|(pane, images)| images.iter().map(move |image| (pane, image)))
            .find(|(_, image)| Some(u64::from(image.id)) == wanted);
        match found {
            Some((pane, image)) if accepted => rpc_ok(
                id,
                json!({
                    "pane": pane,
                    "id": image.id,
                    "format": image.format,
                    "bytes": crate::base64(&image.bytes),
                }),
            ),
            _ => rpc_error(id, "Rejected"),
        }
    }

    /// The image list for `view.frame`: metadata only, the bytes come from `view.image`.
    fn image_list(&self) -> Vec<Value> {
        let mut list: Vec<(&String, &crate::kitty::Image)> = self
            .images
            .iter()
            .flat_map(|(pane, images)| images.iter().map(move |image| (pane, image)))
            .collect();
        list.sort_by_key(|(pane, image)| ((*pane).clone(), image.seq));
        list.into_iter()
            .map(|(pane, image)| {
                json!({
                    "pane": pane,
                    "id": image.id,
                    "seq": image.seq,
                    "row": image.row,
                    "col": image.col,
                    "format": image.format,
                    "width": image.width,
                    "height": image.height,
                    "len": image.bytes.len(),
                })
            })
            .collect()
    }

    fn scroll_view(&mut self, id: &Value, params: &Value) -> String {
        if self.view(params).is_none() {
            return rpc_error(id, "Rejected");
        }
        let rows = params["rows"].as_u64().unwrap_or(0).min(u16::MAX as u64) as usize;
        let snapshot = if rows > 0 && self.view(params).is_some_and(|v| v.navigation.is_none()) {
            let pane = self.view_pane(params, &self.primary);
            let mut nav = self.restored.get(pane).cloned().unwrap_or_default();
            nav.rows = rows;
            if let Some(screen) = self.screens.get(pane) {
                let screen = screen.lock().expect("screen");
                let previous = nav.lines.len();
                nav.append(screen.primary_history(params["styles"] == true));
                // A fresh shell may have only a prompt. Keep restored output above its viewport.
                let total = previous + screen.term.scrollback_rows() + usize::from(screen.rows);
                if previous > 0 && nav.lines.len() < total {
                    nav.lines.resize(total, String::new());
                }
            } else {
                nav.lines = self
                    .primary_log
                    .get(self.view_pane(params, &self.primary))
                    .map(|log| log.lines().map(str::to_owned).collect())
                    .unwrap_or_default();
            }
            nav.top = nav.bottom();
            Some(nav)
        } else {
            None
        };
        let view = self.view_mut(params).expect("validated client");
        if rows > 0 {
            if snapshot.is_some() {
                view.navigation = snapshot;
            }
            let nav = view.navigation.as_mut().expect("navigation started");
            nav.rows = rows;
            nav.top = if let Some(line) = params["line"].as_u64() {
                (line as usize).min(nav.bottom())
            } else {
                nav.top
                    .saturating_add_signed(params["delta"].as_i64().unwrap_or_default() as isize)
                    .min(nav.bottom())
            };
            let mut page = nav.page();
            if params["styles"] == true && nav.top < nav.styles.len() {
                page["styles"] =
                    json!(&nav.styles[nav.top..(nav.top + rows).min(nav.styles.len())]);
            }
            return rpc_ok(id, page);
        }
        view.navigation = None;
        let offset = params
            .get("offset")
            .and_then(|offset| offset.as_u64())
            .unwrap_or(0);
        view.scroll = offset;
        let client = view.id.clone();
        rpc_ok(id, json!({"client": client, "scroll": offset}))
    }

    fn select_view(&mut self, id: &Value, params: &Value) -> String {
        let text = params
            .get("text")
            .and_then(|text| text.as_str())
            .unwrap_or("")
            .to_string();
        let Some(view) = self.view_mut(params) else {
            return rpc_error(id, "Rejected");
        };
        view.selection = if text.is_empty() { None } else { Some(text) };
        rpc_ok(id, json!({"selected": view.selection.is_some()}))
    }

    fn copy_view(&mut self, id: &Value, params: &Value) -> String {
        let Some(view) = self.view_mut(params) else {
            return rpc_error(id, "Rejected");
        };
        if let Some(text) = view.selection.clone().filter(|text| !text.is_empty()) {
            view.clipboard = Some(text);
        }
        let text = view.clipboard.clone();
        rpc_ok(id, json!({"clipboard": text}))
    }

    fn search_view(&self, id: &Value, params: &Value) -> String {
        let client = params
            .get("client")
            .and_then(|client| client.as_str())
            .unwrap_or("");
        let query = params
            .get("query")
            .and_then(|query| query.as_str())
            .unwrap_or("");
        if query.is_empty() || !self.views.iter().any(|view| view.id == client) {
            return rpc_ok(id, json!({"hits": []}));
        }
        let pane = self.view_pane(params, &self.primary);
        let mut hits = Vec::new();
        let primary = self.primary_log.get(pane).map(String::as_str).unwrap_or("");
        if let Some(nav) = self.view(params).and_then(|v| v.navigation.as_ref()) {
            for (line, text) in nav.lines.iter().enumerate() {
                if text.contains(query) {
                    hits.push(json!({"source":"scrollback","line":line}));
                }
            }
        } else if primary.contains(query) {
            hits.push(json!({"source": "scrollback", "text": query}));
        }
        if let Ok(Value::Array(blocks)) = self.list_blocks(&json!({"pane":pane})) {
            for block in blocks {
                if block["fullscreen"] == true {
                    continue;
                }
                if let Some(command) = block["command_typed"]
                    .as_str()
                    .filter(|cmd| cmd.contains(query))
                {
                    hits.push(json!({"source": "block", "text": command}));
                }
            }
        }
        rpc_ok(id, json!({"hits": hits}))
    }

    fn look_view(&mut self, id: &Value, params: &Value) -> String {
        let names = self.occupant_names();
        let Some(view) = self.view_mut(params) else {
            return rpc_error(id, "Rejected");
        };
        for name in names {
            if !view.seen_names.iter().any(|seen| seen == &name) {
                view.seen_names.push(name);
            }
        }
        view.notices
            .retain(|notice| notice.get("kind").and_then(|kind| kind.as_str()) != Some("done"));
        view.badge_seen = true;
        view.badge_failed = false;
        rpc_ok(id, json!({"seen": true, "failed": false}))
    }

    fn note_failure(&mut self, pane: &str, row: &Value) {
        for view in &mut self.views {
            view.badge_seen = false;
            view.badge_failed = true;
            view.notices.push(json!({"kind": "failed"}));
        }
        self.push(
            "notifications",
            json!({"kind":"failed", "pane":pane, "block":row["id"],
                   "command":row["command_typed"], "exit":row["exit_code"]}),
        );
    }

    fn note_ask(&mut self, prompt: &str) {
        for view in &mut self.views {
            view.notices.push(json!({"kind": "ask", "prompt": prompt}));
        }
    }

    fn note_done(&mut self, name: &str) {
        for view in &mut self.views {
            if view.seen_names.iter().any(|seen| seen == name) {
                continue;
            }
            view.notices.push(json!({"kind": "done", "name": name}));
        }
    }

    fn occupant_names(&mut self) -> Vec<String> {
        let ids: Vec<String> = self.lives.keys().cloned().collect();
        let mut names = Vec::new();
        for id in ids {
            let Some(live) = self.lives.get_mut(&id) else {
                continue;
            };
            let Value::Array(items) = live.occupants_json() else {
                continue;
            };
            for item in items {
                if let Some(name) = item.get("name").and_then(|name| name.as_str()) {
                    names.push(name.to_string());
                }
            }
        }
        names
    }

    fn view(&self, params: &Value) -> Option<&View> {
        let client = params.get("client").and_then(|client| client.as_str())?;
        self.views.iter().find(|view| view.id == client)
    }

    fn view_mut(&mut self, params: &Value) -> Option<&mut View> {
        let client = params.get("client").and_then(|client| client.as_str())?;
        self.views.iter_mut().find(|view| view.id == client)
    }

    fn tree(&mut self) -> Value {
        let infos: Vec<_> = self
            .layout
            .pane_infos()
            .into_iter()
            .filter(|pane| !pane.ended)
            .collect();
        let mut rows = Vec::new();
        for info in infos {
            let occupants = self
                .lives
                .get_mut(&info.id)
                .map(|live| live.occupants_json())
                .unwrap_or_else(|| Value::Array(Vec::new()));
            let progress = self
                .vt
                .get(&info.id)
                .and_then(|state| state.progress.clone())
                .map(|(state, value)| json!({"state": state, "value": value}));
            let agent = self
                .lives
                .get(&info.id)
                .map(|live| live.agent_json())
                .unwrap_or(Value::Null);
            let mut row = json!({
                "id": info.id,
                "workspace": info.workspace,
                "occupants": occupants,
                "progress": progress,
                "agent": agent,
                "remote": self.layout.remote(&info.id),
                "from_chat": self.lives.get(&info.id).is_some_and(|live| live.last_from_chat()),
            });
            if self
                .lives
                .get(&info.id)
                .is_some_and(|live| live.reply.is_some())
            {
                row["reply"] = json!(true);
            }
            rows.push(row);
        }
        Value::Array(rows)
    }

    fn open_asks(&self) -> Value {
        let mut rows = Vec::new();
        for (pane, live) in &self.lives {
            let Value::Array(items) = live.asks_json() else {
                continue;
            };
            for item in items {
                if item.get("state").and_then(|state| state.as_str()) != Some("open") {
                    continue;
                }
                rows.push(json!({
                    "id": item.get("id").cloned().unwrap_or(Value::Null),
                    "pane": pane,
                    "occupant": item.get("occupant").cloned().unwrap_or(Value::Null),
                    "prompt": item.get("prompt").cloned().unwrap_or(Value::Null),
                    "choices": item.get("choices").cloned().unwrap_or(Value::Null),
                    "state": "open",
                }));
            }
        }
        Value::Array(rows)
    }

    /// `model.complete` as a job that needs no bus state, so the caller can run it
    /// off the main loop. `None` for every other method.
    pub fn model_job(request: &str) -> Option<Box<dyn FnOnce() -> String + Send>> {
        let value: Value = serde_json::from_str(request).ok()?;
        let method = value.get("method").and_then(|method| method.as_str());
        if method == Some("model.cancel") {
            let id = value.get("id").cloned().unwrap_or(Value::Null);
            let cancel = value["params"]
                .get("id")
                .and_then(|id| id.as_str())
                .unwrap_or("")
                .to_string();
            return Some(Box::new(move || {
                crate::model::cancel(&cancel);
                rpc_ok(&id, json!({}))
            }));
        }
        if method != Some("model.complete") {
            return None;
        }
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        if let Some(chat) = value["params"].get("chat").cloned() {
            return Some(Box::new(move || {
                match serde_json::from_value(chat)
                    .map_err(|_| ())
                    .and_then(crate::model::chat)
                {
                    Ok(reply) => rpc_ok(&id, json!({"reply":reply})),
                    Err(()) => rpc_error(&id, "Rejected"),
                }
            }));
        }
        let prompt = value
            .get("params")
            .and_then(|params| params.get("prompt"))
            .and_then(|prompt| prompt.as_str())
            .unwrap_or("")
            .to_string();
        Some(Box::new(move || {
            if prompt.is_empty() {
                return rpc_error(&id, "Rejected");
            }
            match crate::model::complete(&prompt) {
                Ok(reply) => rpc_ok(&id, json!({"reply": reply})),
                Err(()) => rpc_error(&id, "Rejected"),
            }
        }))
    }

    /// A call with no known peer: `view.attach` is refused. Use `call_from` to vouch.
    pub fn call(&mut self, request: &str, alt: bool, mouse: bool) -> (String, Vec<u8>) {
        self.call_from(request, alt, mouse, || false)
    }
    pub fn call_from(
        &mut self,
        request: &str,
        alt: bool,
        mouse: bool,
        outside: impl FnOnce() -> bool,
    ) -> (String, Vec<u8>) {
        let value: Value = match serde_json::from_str(request) {
            Ok(value) => value,
            Err(_) => {
                return (
                    json!({
                        "jsonrpc": "2.0",
                        "id": null,
                        "error": {"code": -32700, "message": "Parse error"}
                    })
                    .to_string(),
                    Vec::new(),
                );
            }
        };
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        let method = value
            .get("method")
            .and_then(|method| method.as_str())
            .unwrap_or("");
        let params = value.get("params").cloned().unwrap_or(Value::Null);
        let view_principal = if matches!(
            method,
            "view.show"
                | "view.focus"
                | "view.input"
                | "view.click"
                | "view.wheel"
                | "view.mouse"
                | "view.answer"
                | "view.appearance"
                | "look.set"
                | "guard.set"
                | "pane.remote"
                | "pane.reply"
        ) {
            let Some(view) = self.view(&params) else {
                return (rpc_error(&id, "Rejected"), Vec::new());
            };
            let token = params["token"].as_str().unwrap_or_default();
            if !matches_secret(token, &view.token) {
                return (rpc_error(&id, "Rejected"), Vec::new());
            }
            (method == "view.answer").then(|| view.principal.clone())
        } else {
            None
        };
        if method == "view.attach" {
            return (self.attach_view(&id, &params, outside), Vec::new());
        }
        if let Some(response) = self.view_call(&id, method, &params) {
            return (response, Vec::new());
        }
        if method == "view.click" {
            let (response, bytes) = self.click_view(&id, &params, alt, mouse);
            return (response, bytes);
        }
        if method == "view.wheel" {
            return self.wheel_view(&id, &params);
        }
        if method == "view.mouse" {
            return self.mouse_view(&id, &params);
        }
        if method == "view.input" {
            let keys = params
                .get("keys")
                .and_then(|keys| keys.as_str())
                .unwrap_or("");
            let pane = self
                .view_pane(&params, self.keyboard().unwrap_or(&self.primary))
                .to_owned();
            let (alt, mouse) = self.screen_flags(&pane, alt, mouse);
            let bytes = if let Some(paste) = params.get("paste") {
                let Some(text) = paste.as_str().filter(|s| {
                    s.len() <= crate::frame::MAX_FRAME as usize && params.get("keys").is_none()
                }) else {
                    return (rpc_error(&id, "Rejected"), Vec::new());
                };
                self.lives
                    .get_mut(&pane)
                    .map(|live| live.paste(text, alt, mouse))
                    .unwrap_or_default()
            } else {
                self.handle_key_on(&pane, keys, alt, mouse)
            };
            if !bytes.is_empty() {
                let paste = params["paste"].is_string();
                if let Some(live) = self.lives.get_mut(&pane) {
                    let blocked = live
                        .agent_pair()
                        .is_some_and(|(_, state)| state == "blocked");
                    live.note_view_input(keys, paste, blocked);
                }
                self.note_answer(&pane, paste || crate::report::answers(keys));
            }
            self.staged_pane = Some(pane);
            return (rpc_ok(&id, json!({"wrote": bytes.len()})), bytes);
        }
        if method == "pane.reply" {
            let pane = params["pane"].as_str().unwrap_or_default();
            let reply = self.lives.get(pane).and_then(|live| live.reply.as_deref());
            return (
                match reply {
                    Some(text) => rpc_ok(&id, json!({"text": text})),
                    None => rpc_error(&id, "NoReply"),
                },
                Vec::new(),
            );
        }
        if method == "pane.remote" {
            return (self.set_pane_remote(&id, &params), Vec::new());
        }
        if method == "agent.send" {
            return self.agent_send(&id, &params);
        }
        if method == "agent.event" {
            return (self.agent_event(&id, &params), Vec::new());
        }
        if method == "agent.decision" {
            return (self.agent_decision(&id, &params), Vec::new());
        }
        if method == "agent.decide" {
            return (self.agent_decide(&id, &params), Vec::new());
        }
        if method == "guard.get" {
            return (rpc_ok(&id, json!(self.guards)), Vec::new());
        }
        if method == "guard.set" {
            let Ok(guards) =
                serde_json::from_value::<crate::guard::Guards>(params["guards"].clone())
            else {
                return (rpc_error(&id, "Invalid guards"), Vec::new());
            };
            if guards.save(&self.state_dir).is_err() {
                return (rpc_error(&id, "Rejected"), Vec::new());
            }
            self.guards = guards;
            return (rpc_ok(&id, json!(self.guards)), Vec::new());
        }
        if method == "look.get" {
            return (rpc_ok(&id, json!(self.look)), Vec::new());
        }
        if method == "look.set" {
            return (self.set_look(&id, &params), Vec::new());
        }
        if method == "view.frame" {
            let tree = self.tree();
            let client = params
                .get("client")
                .and_then(|client| client.as_str())
                .unwrap_or("");
            let view = self.views.iter().find(|view| view.id == client);
            let scroll = view.map(|view| view.scroll).unwrap_or(0);
            let selection = view.and_then(|view| view.selection.clone());
            let clipboard = view.and_then(|view| view.clipboard.clone());
            let notices = view
                .map(|view| Value::Array(view.notices.clone()))
                .unwrap_or_else(|| Value::Array(Vec::new()));
            let badge = view
                .map(|view| json!({"seen": view.badge_seen, "failed": view.badge_failed}))
                .unwrap_or_else(|| json!({"seen": false, "failed": false}));
            let images = if view.is_some_and(|view| view.images) {
                self.image_list()
            } else {
                Vec::new()
            };
            let shown = self.view_pane(&params, &self.primary);
            let shown_vt = self.vt.get(shown);
            let pointer = shown_vt
                .filter(|_| view.is_some_and(|view| view.focused))
                .and_then(|state| state.pointer.clone());
            let kitty_flags = view
                .filter(|view| view.kitty)
                .map(|_| shown_vt.map_or(0, |state| state.kitty_flags));
            let links: Vec<Value> = self
                .vt
                .get(shown)
                .map(|state| {
                    state
                        .links
                        .iter()
                        .map(|(row, start, end, url)| {
                            json!({"row": row, "start": start, "end": end, "url": url})
                        })
                        .collect()
                })
                .unwrap_or_default();
            let text = self
                .lives
                .get(shown)
                .map(|live| live.screen().to_string())
                .unwrap_or_default();
            let mut scrollback_rows = self.restored.get(shown).map_or(0, |nav| nav.lines.len());
            // One lock for both: output between them would make the shape read every row again.
            let (paint, cursor) = self
                .screens
                .get(shown)
                .map(|screen| {
                    let screen = screen.lock().expect("screen");
                    scrollback_rows += screen.term.scrollback_rows();
                    let paint = screen.paint();
                    let (row, col, visible) = screen.cursor();
                    let shape = screen.cursor_shape();
                    let cursor =
                        json!({"row": row, "col": col, "visible": visible, "shape": shape});
                    (paint, cursor)
                })
                .unwrap_or_default();
            let panes: Vec<Value> = self
                .layout
                .pane_infos()
                .into_iter()
                .filter(|pane| !pane.ended)
                .map(|pane| json!({"id": pane.id, "workspace": pane.workspace, "cwd": pane.cwd}))
                .collect();
            let mut frame = json!({
                "text": text,
                "paint": paint,
                "text_pane": shown,
                "scrollback_rows": scrollback_rows,
                "shown": shown,
                "status": self.status_for(shown, alt, mouse),
                "history": self.history(8),
                "panes": panes,
                "tree": tree,
                "asks": self.open_asks(),
                "scroll": scroll,
                "selection": selection,
                "clipboard": clipboard,
                "notices": notices,
                "badge": badge,
                "images": images,
                "links": links,
                "pointer": pointer,
                "wheel": shown_vt.is_some_and(|state| state.wheel),
                "mouse": shown_vt.is_some_and(|state| state.mouse),
                "kitty_flags": kitty_flags,
                "cursor": cursor,
                "colors": self.default_colors(),
                "layout": self.layout_with_labels(),
                "secret": self.secret.contains(shown),
            });
            if let Some(nav) = self.view(&params).and_then(|v| v.navigation.as_ref()) {
                frame["navigation"] = nav.page();
            }
            // The frame's version: equal versions are equal frames. `view.frame` with
            // `after` set to the current version is held until it changes (M36).
            let version = {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                frame.to_string().hash(&mut hasher);
                format!("{:016x}", hasher.finish())
            };
            frame["version"] = json!(version);
            return (rpc_ok(&id, frame), Vec::new());
        }
        if let Some(job) = Self::model_job(request) {
            return (job(), Vec::new());
        }
        if params.get("worktree").is_some() && matches!(method, "pane.create" | "pane.split") {
            let response = match self.worktree_job(request) {
                Some(job) => job()(self),
                None => rpc_error(&id, "Rejected"),
            };
            return (response, Vec::new());
        }
        if self.claims.contains_key(method)
            || (!crate::extensions::core_method(method) && method.contains('.'))
        {
            return (rpc_error(&id, "Unavailable"), Vec::new());
        }
        if let Some(response) = self.layout_call(&id, method, &params) {
            return (response, Vec::new());
        }
        let pane = match self.route(method, &params) {
            Ok(pane) => pane,
            Err(message) => return (rpc_error(&id, message), Vec::new()),
        };
        let (use_alt, use_mouse) = self.screen_flags(&pane, alt, mouse);
        self.staged_pane = Some(pane.clone());
        let Some(live) = self.lives.get_mut(&pane) else {
            return (rpc_error(&id, "UnknownPane"), Vec::new());
        };
        let (response, bytes) =
            live.call_from(request, use_alt, use_mouse, view_principal.as_deref());
        let _ = live;
        self.note_call(&pane, method, &response);
        (response, bytes)
    }

    pub fn start_wait(
        &mut self,
        request: &str,
        alt: bool,
        mouse: bool,
    ) -> Option<Result<Wait, String>> {
        let value: Value = serde_json::from_str(request).ok()?;
        let method = value
            .get("method")
            .and_then(|method| method.as_str())
            .unwrap_or("");
        let params = value.get("params").cloned().unwrap_or(Value::Null);
        let waits = method == "pane.wait_for"
            || method == "occupant.start"
            || (method == "block.run"
                && params.get("wait").and_then(|wait| wait.as_bool()) == Some(true));
        if !waits {
            return None;
        }
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        let pane = match self.resolve(&params) {
            Ok(pane) => pane,
            Err(message) => return Some(Err(rpc_error(&id, message))),
        };
        let (use_alt, use_mouse) = self.screen_flags(&pane, alt, mouse);
        let outcome = {
            let live = self.lives.get_mut(&pane)?;
            live.start_wait(request, use_alt, use_mouse)?
        };
        let mut outcome = outcome;
        if let Ok(Wait::Pending(ref mut wait)) = outcome {
            wait.pane = pane.clone();
        }
        self.staged_pane = Some(pane.clone());
        if method == "occupant.start" && outcome.is_ok() {
            let name = params
                .get("name")
                .and_then(|name| name.as_str())
                .unwrap_or("");
            if let Some(row) = self
                .lives
                .get(&pane)
                .and_then(|live| live.occupant_row(name))
            {
                self.push("occupants", row);
            }
        }
        Some(outcome)
    }

    pub fn poll_wait(&self, wait: &PendingWait, alt: bool, mouse: bool) -> Option<String> {
        let pane = if wait.pane.is_empty() {
            self.primary.as_str()
        } else {
            wait.pane.as_str()
        };
        let (alt, mouse) = self.screen_flags(pane, alt, mouse);
        self.lives.get(pane)?.poll_wait(wait, alt, mouse)
    }

    pub fn timeout_reply(&self, wait: &PendingWait) -> String {
        let pane = if wait.pane.is_empty() {
            self.primary.as_str()
        } else {
            wait.pane.as_str()
        };
        self.lives
            .get(pane)
            .map(|live| live.timeout_reply(wait))
            .unwrap_or_else(|| wait.timed_out())
    }

    fn screen_flags(&self, pane: &str, alt: bool, mouse: bool) -> (bool, bool) {
        if pane == self.primary {
            (alt, mouse)
        } else {
            self.flags.get(pane).copied().unwrap_or((false, false))
        }
    }

    fn resolve(&self, params: &Value) -> Result<String, &'static str> {
        match params.get("pane").and_then(|pane| pane.as_str()) {
            Some(id) => {
                let known = self.layout.record(id).is_some_and(|record| !record.ended)
                    && self.lives.contains_key(id);
                if known {
                    Ok(id.to_string())
                } else {
                    Err("UnknownPane")
                }
            }
            None => Ok(self.primary.clone()),
        }
    }

    fn route(&self, method: &str, params: &Value) -> Result<String, &'static str> {
        match method {
            "block.get" | "block.rerun" | "block.ack" => {
                let id = params.get("id").and_then(|id| id.as_str()).unwrap_or("");
                self.pane_with_block(id).ok_or("Rejected")
            }
            "ask.answer" => Err("Rejected"),
            "view.answer" => {
                let id = params.get("id").and_then(|id| id.as_str()).unwrap_or("");
                self.pane_with_ask(id).ok_or("Rejected")
            }
            "occupant.report_state" => {
                let name = params
                    .get("name")
                    .and_then(|name| name.as_str())
                    .unwrap_or("");
                Ok(self
                    .pane_with_occupant(name)
                    .unwrap_or_else(|| self.primary.clone()))
            }
            "occupant.list" | "ask.list" => Ok(self.primary.clone()),
            _ => self.resolve(params),
        }
    }

    /// An install downloads or builds, so it runs beside the loop like a worktree.
    /// `None` leaves a bad name or token to `extension_change`, which rejects it.
    pub fn install_job(&self, line: &str) -> Option<WorktreeJob> {
        if !line.contains("extension.install") {
            return None;
        }
        let request: Value = serde_json::from_str(line).ok()?;
        let params = &request["params"];
        let name = params["name"].as_str()?.to_owned();
        if request["method"] != "extension.install"
            || !crate::extensions::valid_name(&name)
            || !self.view_token_ok(params)
        {
            return None;
        }
        let from = params["from"].as_str().map(PathBuf::from);
        let id = request["id"].clone();
        let state = self.state_dir.clone();
        Some(Box::new(move || {
            let staged = match from {
                Some(from) => crate::extensions::stage_from(&state, &from),
                None => crate::extensions::stage_catalog(&state, &name),
            };
            Box::new(
                move |bus| match staged.and_then(|staged| bus.finish_install(staged)) {
                    Ok(result) => rpc_ok(&id, result),
                    Err(message) => rpc_error(&id, &message),
                },
            )
        }))
    }

    fn finish_install(&mut self, staged: crate::extensions::Staged) -> Result<Value, String> {
        let manifest = staged.commit(&self.state_dir)?;
        let name = manifest.name;
        self.installed.insert(
            name.clone(),
            crate::extensions::Installed {
                version: manifest.version.clone(),
                enabled: true,
            },
        );
        crate::extensions::save_state(&self.state_dir, &self.installed)?;
        // An update replaces the process that runs the old version.
        if manifest.kind == "service" {
            self.restart_extension(&name);
        } else {
            self.ext_state.remove(&name);
        }
        self.push("extensions", json!({"name": name, "state": "installed"}));
        Ok(json!({"name": name, "version": manifest.version}))
    }

    fn restart_extension(&mut self, name: &str) {
        self.ext_jobs.push(ExtCmd::Stop(name.to_string()));
        self.ext_jobs.push(ExtCmd::Start(name.to_string()));
        self.extension_stopped(name);
        self.ext_state.insert(name.to_string(), "starting".into());
    }

    pub fn worktree_job(&self, line: &str) -> Option<WorktreeJob> {
        if !line.contains("worktree") {
            return None;
        }
        let request: Value = serde_json::from_str(line).ok()?;
        let split = match request["method"].as_str()? {
            "pane.split" => true,
            "pane.create" => false,
            _ => return None,
        };
        let params = &request["params"];
        let branch = params.get("worktree")?["branch"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let base = params["worktree"]["base"].as_str().map(str::to_owned);
        let id = request["id"].clone();
        let source = if split || params.get("pane").is_some() {
            self.resolve(params).ok()
        } else {
            self.layout.keyboard().map(str::to_owned)
        };
        let direction = params["direction"].as_str().unwrap_or_default().to_owned();
        let focus = params["focus"] == true;
        let cwd = source
            .as_deref()
            .filter(|pane| {
                !branch.is_empty()
                    && !branch.starts_with('/')
                    && params.get("ssh").is_none()
                    && params.get("cwd").is_none()
                    && self.layout.record(pane).is_some_and(|p| p.ssh.is_none())
                    && (!split || self.layout.accepts_split(pane, &direction))
            })
            .and_then(|pane| self.last_cwd(pane));
        Some(Box::new(move || {
            let path = cwd.and_then(|cwd| crate::worktree::add(&cwd, &branch, base.as_deref()));
            Box::new(move |bus| {
                let Some(path) = path else {
                    return rpc_error(&id, "Rejected");
                };
                let created = if split {
                    bus.layout
                        .split_at(
                            source.as_deref().unwrap_or_default(),
                            &direction,
                            focus,
                            Some(path),
                        )
                        .ok()
                } else {
                    bus.layout.create_pane(Some(path))
                };
                let Some(created) = created else {
                    return rpc_error(&id, "Rejected");
                };
                bus.layout.mark_worktree(&created, branch);
                if focus && !split {
                    bus.layout.focus_pane(&created);
                }
                bus.insert_live(created.clone());
                let mut result = json!({"id":created,"layout":bus.broadcast_layout()});
                if split {
                    result["direction"] = json!(direction);
                }
                rpc_ok(&id, result)
            })
        }))
    }

    fn layout_call(&mut self, id: &Value, method: &str, params: &Value) -> Option<String> {
        let result = match method {
            "workspace.list" => Ok(json!(self
                .layout
                .workspace_infos()
                .into_iter()
                .map(|(id, name)| json!({"id": id, "name": name}))
                .collect::<Vec<_>>())),
            "workspace.create" => {
                let name = params
                    .get("name")
                    .and_then(|name| name.as_str())
                    .unwrap_or("");
                if name.is_empty() {
                    Err("Rejected")
                } else {
                    let created = self.layout.new_workspace(name);
                    Ok(json!({"id": created, "name": name}))
                }
            }
            "pane.list" => Ok(json!(self
                .layout
                .pane_infos()
                .into_iter()
                .filter(|pane| !pane.ended)
                .map(|pane| {
                    let agent = self
                        .lives
                        .get(&pane.id)
                        .map(|live| live.agent_json())
                        .unwrap_or(Value::Null);
                    json!({"id": pane.id, "workspace": pane.workspace, "tab": pane.tab, "tab_title": pane.tab_title, "title": pane.title, "cwd": pane.cwd, "ssh": pane.ssh, "aborted": pane.aborted, "tiles": pane.tiles, "agent": agent, "remote": pane.remote})
                })
                .collect::<Vec<_>>())),
            "pane.create" => {
                let source = self
                    .layout
                    .keyboard()
                    .unwrap_or(self.primary.as_str())
                    .to_string();
                let cwd = params
                    .get("cwd")
                    .and_then(|cwd| cwd.as_str())
                    .map(PathBuf::from)
                    .or_else(|| self.last_cwd(&source));
                match ssh_param(params) {
                    Err(()) => Err("Rejected"),
                    Ok(ssh) => match self.layout.create_pane(cwd) {
                    Some(created) => {
                        if let Some(args) = ssh {
                            self.layout.set_ssh(&created, args);
                        }
                        self.insert_live(created.clone());
                        if params.get("focus").and_then(|focus| focus.as_bool()) == Some(true) {
                            self.layout.focus_pane(&created);
                        }
                        let layout = self.broadcast_layout();
                        Ok(json!({"id": created, "layout": layout}))
                    }
                    None => Err("Rejected"),
                    },
                }
            }
            "pane.close" => {
                let pane = params
                    .get("pane")
                    .and_then(|pane| pane.as_str())
                    .unwrap_or("");
                let open = self.layout.record(pane).is_some_and(|record| !record.ended);
                if !open {
                    Err("UnknownPane")
                } else {
                    self.process_exited(pane);
                    Ok(json!({"id": pane, "closed": true}))
                }
            }
            "pane.split" => {
                let direction = params
                    .get("direction")
                    .and_then(|direction| direction.as_str())
                    .unwrap_or("");
                let ssh = ssh_param(params);
                if direction.is_empty() || ssh.is_err() {
                    Err("Rejected")
                } else {
                    match self.resolve(params) {
                        Err(message) => Err(message),
                        Ok(pane) => {
                            let cwd = params
                                .get("cwd")
                                .and_then(|cwd| cwd.as_str())
                                .map(PathBuf::from)
                                .or_else(|| self.last_cwd(&pane));
                            let focus = params
                                .get("focus")
                                .and_then(|focus| focus.as_bool())
                                .unwrap_or(false);
                            match self.layout.split_at(&pane, direction, focus, cwd) {
                                Ok(created) => {
                                    if let Ok(Some(args)) = ssh {
                                        self.layout.set_ssh(&created, args);
                                    }
                                    self.insert_live(created.clone());
                                    let layout = self.broadcast_layout();
                                    Ok(json!({
                                        "id": created,
                                        "direction": direction,
                                        "layout": layout,
                                    }))
                                }
                                Err(SplitError::UnknownPane) => Err("UnknownPane"),
                                Err(SplitError::Full) => Err("Rejected"),
                            }
                        }
                    }
                }
            }
            "pane.move" => {
                let pane = params
                    .get("pane")
                    .and_then(|pane| pane.as_str())
                    .unwrap_or("");
                let tab = params.get("tab").and_then(|tab| tab.as_str()).unwrap_or("");
                let focus = params.get("focus").and_then(|focus| focus.as_bool()) == Some(true);
                if pane.is_empty() || tab.is_empty() {
                    Err("Rejected")
                } else {
                    match self.layout.move_pane(pane, tab) {
                        Some(()) => {
                            if focus {
                                self.layout.focus_pane(pane);
                            }
                            Ok(json!({"layout": self.broadcast_layout()}))
                        }
                        None => Err("UnknownPane"),
                    }
                }
            }
            "pane.zoom" => {
                let pane = params
                    .get("pane")
                    .and_then(|pane| pane.as_str())
                    .unwrap_or("");
                let focus = params.get("focus").and_then(|focus| focus.as_bool()) == Some(true);
                if pane.is_empty() {
                    Err("Rejected")
                } else {
                    match self.layout.zoom(pane) {
                        Some(()) => {
                            if focus {
                                self.layout.focus_pane(pane);
                            }
                            Ok(json!({"layout": self.broadcast_layout()}))
                        }
                        None => Err("UnknownPane"),
                    }
                }
            }
            "tab.create" => {
                let named = params
                    .get("workspace")
                    .and_then(|workspace| workspace.as_str())
                    .unwrap_or("");
                let workspace = if named.is_empty() {
                    self.layout.workspace().to_string()
                } else {
                    named.to_string()
                };
                match self.layout.new_tab(&workspace) {
                    Some(id) => Ok(json!({"id": id, "layout": self.broadcast_layout()})),
                    None => Err("Rejected"),
                }
            }
            "workspace.rename" | "tab.rename" | "pane.rename" => {
                let text = |key: &str| params.get(key).and_then(Value::as_str).unwrap_or("");
                let kind = method.trim_end_matches(".rename");
                let target = text(kind);
                let title = text("title").trim();
                if title.is_empty() || title.chars().any(char::is_control) {
                    Err("Rejected")
                } else if match kind {
                    "workspace" => self.layout.rename_workspace(target, title),
                    "tab" => self.layout.rename_tab(target, title),
                    _ => self.layout.rename_pane(target, title),
                } {
                    Ok(json!({"id": target, "layout": self.broadcast_layout()}))
                } else {
                    Err("Rejected")
                }
            }
            "block.list" => self.list_blocks(params),
            "occupant.list" => Ok(self.merged_occupants()),
            "ask.list" => Ok(self.merged_asks()),
            "events.subscribe" => self.subscribe(params),
            "extension.list" => Ok(self.extension_list()),
            "extension.register" => self.extension_register(params),
            "extension.label" => self.extension_label(params),
            "extension.ask" | "extension.cancel" => self.extension_ask(method, params),
            "extension.install" | "extension.uninstall" | "extension.enable"
            | "extension.disable" | "extension.reload" => {
                return Some(match self.extension_change(method, params) {
                    Ok(result) => rpc_ok(id, result),
                    Err(message) => rpc_error(id, &message),
                });
            }
            _ => return None,
        };
        Some(match result {
            Ok(result) => rpc_ok(id, result),
            Err(message) => rpc_error(id, message),
        })
    }

    fn list_blocks(&self, params: &Value) -> Result<Value, &'static str> {
        let since = params.get("since").and_then(|since| since.as_u64());
        let filter = params.get("filter").and_then(|filter| filter.as_str());
        let pane = params.get("pane").and_then(|pane| pane.as_str());
        let workspace = params
            .get("workspace")
            .and_then(|workspace| workspace.as_str());
        if let Some(filter) = filter {
            if !matches!(
                filter,
                "prompt" | "input" | "running" | "finished" | "aborted" | "failed"
            ) {
                return Err("Rejected");
            }
        }
        let mut rows = match &self.previous {
            Some((index, last)) => index.previous_blocks(*last, pane, workspace, since, filter),
            None => Vec::new(),
        };
        for info in self.layout.pane_infos() {
            if let Some(pane) = pane {
                if info.id != pane {
                    continue;
                }
            }
            if let Some(workspace) = workspace {
                if info.workspace != workspace {
                    continue;
                }
            }
            let Some(live) = self.lives.get(&info.id) else {
                continue;
            };
            rows.extend(live.listed(since, filter)?);
        }
        Ok(Value::Array(rows))
    }

    fn merged_occupants(&mut self) -> Value {
        let ids: Vec<String> = self.lives.keys().cloned().collect();
        let mut rows = Vec::new();
        for id in ids {
            if let Some(Value::Array(items)) =
                self.lives.get_mut(&id).map(|live| live.occupants_json())
            {
                rows.extend(items);
            }
        }
        Value::Array(rows)
    }

    fn merged_asks(&self) -> Value {
        let mut rows = Vec::new();
        for live in self.lives.values() {
            if let Value::Array(items) = live.asks_json() {
                rows.extend(items);
            }
        }
        Value::Array(rows)
    }

    fn subscribe(&mut self, params: &Value) -> Result<Value, &'static str> {
        let filter = params
            .get("filter")
            .and_then(|filter| filter.as_str())
            .unwrap_or("");
        if !matches!(
            filter,
            "blocks" | "occupants" | "asks" | "notifications" | "layout" | "extensions" | "agents"
        ) {
            return Err("Rejected");
        }
        if filter == "agents" && !self.agent_send_ok() {
            return Err("Rejected");
        }
        let cursor = self.events.last().map(|event| event.id).unwrap_or(0);
        if let Some(since) = params.get("since").and_then(|since| since.as_u64()) {
            let ext = self.origin_fd3.clone();
            let events: Vec<Value> = self
                .events
                .iter()
                .filter(|event| event.id > since && event.kind == filter)
                .filter(|event| {
                    filter != "agents"
                        || event.body["to"].as_str().is_some_and(|to| {
                            ext.as_deref().is_some_and(|name| chat_belongs(to, name))
                        })
                })
                .map(|event| json!({"id": event.id, "kind": event.kind, "body": event.body}))
                .collect();
            return Ok(json!({"filter": filter, "cursor": cursor, "events": events}));
        }
        Ok(json!({
            "filter": filter,
            "cursor": cursor,
            "snapshot": self.snapshot(filter),
        }))
    }

    fn snapshot(&mut self, filter: &str) -> Value {
        match filter {
            "blocks" => self
                .list_blocks(&Value::Null)
                .unwrap_or(Value::Array(Vec::new())),
            "occupants" => self.merged_occupants(),
            "asks" => self.merged_asks(),
            "layout" => self.layout_with_labels(),
            "extensions" => self.extension_list(),
            "notifications" => Value::Array(
                self.events
                    .iter()
                    .filter(|event| event.kind == "notifications")
                    .map(|event| event.body.clone())
                    .collect(),
            ),
            _ => Value::Array(Vec::new()),
        }
    }

    fn note_call(&mut self, pane: &str, method: &str, response: &str) {
        let Ok(value) = serde_json::from_str::<Value>(response) else {
            return;
        };
        let Some(result) = value.get("result").cloned() else {
            return;
        };
        match method {
            "block.run" | "block.record" | "block.rerun" => {
                let mut body = result;
                if let Some(object) = body.as_object_mut() {
                    object.insert("method".into(), json!(method));
                }
                self.push("blocks", body);
            }
            "ask.open" => {
                let prompt = result["prompt"].as_str().unwrap_or_default();
                self.note_ask(prompt);
                let notice =
                    json!({"kind":"ask", "pane":pane, "ask":result["id"], "prompt":prompt});
                let mut body = result;
                if let Some(object) = body.as_object_mut() {
                    object.insert("method".into(), json!(method));
                }
                self.push("asks", body);
                self.push("notifications", notice);
            }
            "view.answer" => self.push("asks", result),
            "occupant.report_state" => {
                let done = result.get("state").and_then(|state| state.as_str()) == Some("done");
                let name = result.get("name").cloned().unwrap_or(Value::Null);
                self.push("occupants", result);
                if done {
                    if let Some(name) = name.as_str() {
                        self.note_done(name);
                    }
                    self.push(
                        "notifications",
                        json!({"kind":"done", "pane":pane, "name":name}),
                    );
                }
            }
            _ => {}
        }
    }

    fn layout_with_labels(&self) -> Value {
        let mut tree = self.layout.tree();
        if let Some(panes) = tree.get_mut("panes").and_then(Value::as_array_mut) {
            for pane in panes {
                let id = pane.get("id").and_then(Value::as_str).unwrap_or("");
                pane["labels"] = json!(self.labels.get(id).cloned().unwrap_or_default());
            }
        }
        tree
    }

    fn broadcast_layout(&mut self) -> Value {
        let state = self.layout_with_labels();
        self.push("layout", state.clone());
        state
    }

    fn extension_list(&self) -> Value {
        let catalog = crate::extensions::catalog();
        let mut names: Vec<String> = catalog.iter().map(|entry| entry.name.clone()).collect();
        for name in self.installed.keys() {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        names.sort();
        let rows: Vec<Value> = names
            .into_iter()
            .map(|name| {
                let catalog = catalog.iter().find(|entry| entry.name == name);
                let installed = self.installed.get(&name);
                let manifest = crate::extensions::read_manifest(&crate::extensions::installed_dir(
                    &self.state_dir,
                    &name,
                ))
                .ok();
                let version = installed
                    .map(|item| item.version.clone())
                    .or_else(|| catalog.map(|entry| entry.version.clone()))
                    .unwrap_or_default();
                let catalog_version = catalog.map(|entry| entry.version.as_str()).unwrap_or("");
                let enabled = installed.map(|item| item.enabled).unwrap_or(false);
                let mut state = if installed.is_none() {
                    "not installed"
                } else if !enabled {
                    "disabled"
                } else {
                    self.ext_state
                        .get(&name)
                        .map(String::as_str)
                        .unwrap_or("not running")
                };
                if installed.is_some()
                    && !catalog_version.is_empty()
                    && catalog_version != version
                    && state != "not installed"
                {
                    state = "update available";
                }
                let claimed: Vec<&str> = self
                    .claims
                    .iter()
                    .filter(|(_, claim)| claim.owner == name)
                    .map(|(method, _)| method.as_str())
                    .collect();
                json!({
                    "name": name,
                    "version": version,
                    "description": manifest
                        .as_ref()
                        .map(|item| item.description.clone())
                        .or_else(|| catalog.map(|entry| entry.description.clone()))
                        .unwrap_or_default(),
                    "kind": manifest
                        .as_ref()
                        .map(|item| item.kind.clone())
                        .or_else(|| catalog.map(|entry| entry.kind.clone()))
                        .unwrap_or_else(|| "service".into()),
                    "state": state,
                    "enabled": enabled,
                    "installed": installed.is_some(),
                    "methods": manifest.as_ref().map(|item| item.methods.clone()).unwrap_or_default(),
                    "claimed": claimed,
                    "log": crate::extensions::log_tail(&self.state_dir, &name),
                })
            })
            .collect();
        json!({"extensions": rows})
    }

    fn extension_register(&mut self, params: &Value) -> Result<Value, &'static str> {
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let methods: Vec<String> = params
            .get("methods")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| item.as_str().map(str::to_string))
            .collect();
        if !crate::extensions::valid_name(name) {
            return Err("Rejected");
        }
        let manifest = crate::extensions::read_manifest(&crate::extensions::installed_dir(
            &self.state_dir,
            name,
        ))
        .map_err(|_| "Rejected")?;
        if !self.installed.get(name).is_some_and(|item| item.enabled) {
            return Err("Rejected");
        }
        let fd3 = self.origin_fd3.as_deref() == Some(name);
        let secret_ok = params
            .get("secret")
            .and_then(Value::as_str)
            .is_some_and(|secret| matches_secret(secret, &self.view_secret));
        if fd3 {
            if manifest.kind != "service" {
                return Err("Rejected");
            }
        } else if manifest.kind == "view" && methods.is_empty() && secret_ok && self.origin_outside
        {
            // View extensions register with the attach secret from outside a pane. Calls are
            // forwarded on fd 3 only, so a view has no methods to claim.
        } else {
            return Err("Rejected");
        }
        for method in &methods {
            if crate::extensions::core_method(method) {
                return Err("Rejected");
            }
            if !manifest.methods.iter().any(|listed| listed == method) {
                return Err("Rejected");
            }
            let prefixed = method.starts_with(&format!("{name}."));
            if !prefixed && !crate::extensions::moved_method(method) {
                return Err("Rejected");
            }
            if self
                .claims
                .get(method)
                .is_some_and(|claim| claim.owner != name)
            {
                return Err("Rejected");
            }
        }
        self.claims.retain(|_, claim| claim.owner != name);
        for method in &methods {
            let claim = Claim {
                owner: name.to_string(),
                view_only: manifest.view_methods.contains(method),
            };
            self.claims.insert(method.clone(), claim);
        }
        self.registered.insert(self.origin_conn, name.to_string());
        self.ext_state.insert(name.to_string(), "running".into());
        self.push("extensions", json!({"name": name, "state": "running"}));
        Ok(json!({"name": name, "methods": methods}))
    }

    fn extension_ask(&mut self, method: &str, params: &Value) -> Result<Value, &'static str> {
        let name = self.registered.get(&self.origin_conn).ok_or("Rejected")?;
        if !self.extension_enabled(name) {
            return Err("Rejected");
        }
        let pane = params["pane"].as_str().ok_or("Rejected")?;
        let live = self.lives.get_mut(pane).ok_or("UnknownPane")?;
        if method == "extension.cancel" {
            let id = params["id"].as_str().ok_or("Rejected")?;
            let row = live
                .cancel_extension_asks(name, Some(id))
                .pop()
                .ok_or("Rejected")?;
            self.push("asks", row.clone());
            return Ok(row);
        }
        let valid = |s: &str| !s.trim().is_empty() && !s.chars().any(char::is_control);
        let prompt = params["prompt"]
            .as_str()
            .filter(|s| valid(s))
            .ok_or("Rejected")?;
        let labels: Vec<String> =
            serde_json::from_value(params["choices"].clone()).map_err(|_| "Rejected")?;
        if labels.is_empty()
            || labels
                .iter()
                .enumerate()
                .any(|(i, label)| !valid(label) || labels[..i].contains(label))
        {
            return Err("Rejected");
        }
        let row = live.extension_ask(name, pane, prompt, labels);
        self.note_call(pane, "ask.open", &rpc_ok(&Value::Null, row.clone()));
        Ok(row)
    }

    fn extension_label(&mut self, params: &Value) -> Result<Value, &'static str> {
        let Some(name) = self
            .registered
            .get(&self.origin_conn)
            .cloned()
            .or_else(|| self.origin_fd3.clone())
            .filter(|name| self.extension_enabled(name))
        else {
            return Err("Rejected");
        };
        let pane = params.get("pane").and_then(Value::as_str).unwrap_or("");
        if !self.lives.contains_key(pane) {
            return Err("UnknownPane");
        }
        let text = params.get("text").and_then(Value::as_str).unwrap_or("");
        if text.chars().count() > 60 || text.chars().any(char::is_control) {
            return Err("Rejected");
        }
        let url = params.get("url").and_then(Value::as_str);
        if let Some(url) = url {
            if !url.starts_with("https://") {
                return Err("Rejected");
            }
        }
        let labels = self.labels.entry(pane.to_string()).or_default();
        labels
            .retain(|label| label.get("extension").and_then(Value::as_str) != Some(name.as_str()));
        if !text.is_empty() {
            labels.push(json!({"extension": name, "text": text, "url": url}));
        }
        if labels.is_empty() {
            self.labels.remove(pane);
        }
        self.broadcast_layout();
        Ok(json!({"pane": pane, "text": text}))
    }

    fn extension_change(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        if !self.view_token_ok(params) {
            return Err("Rejected".into());
        }
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        if !crate::extensions::valid_name(name) {
            return Err("Rejected".into());
        }
        match method {
            "extension.uninstall" => {
                if !self.installed.contains_key(name) {
                    return Err("Rejected".into());
                }
                self.ext_jobs.push(ExtCmd::Stop(name.to_string()));
                self.claims.retain(|_, claim| claim.owner != name);
                self.clear_extension_ui(name);
                crate::extensions::uninstall(&self.state_dir, name)?;
                self.installed.remove(name);
                self.ext_state.remove(name);
                crate::extensions::save_state(&self.state_dir, &self.installed)?;
                self.push(
                    "extensions",
                    json!({"name": name, "state": "not installed"}),
                );
                Ok(json!({"name": name}))
            }
            "extension.enable" => {
                let Some(item) = self.installed.get_mut(name) else {
                    return Err("Rejected".into());
                };
                item.enabled = true;
                crate::extensions::save_state(&self.state_dir, &self.installed)?;
                if self.extension_kind(name) == "service" {
                    self.ext_state.insert(name.to_string(), "starting".into());
                    self.ext_jobs.push(ExtCmd::Start(name.to_string()));
                } else {
                    self.ext_state.remove(name);
                }
                self.push("extensions", json!({"name": name, "state": "enabled"}));
                Ok(json!({"name": name}))
            }
            "extension.disable" => {
                let Some(item) = self.installed.get_mut(name) else {
                    return Err("Rejected".into());
                };
                item.enabled = false;
                crate::extensions::save_state(&self.state_dir, &self.installed)?;
                self.ext_jobs.push(ExtCmd::Stop(name.to_string()));
                self.claims.retain(|_, claim| claim.owner != name);
                self.clear_extension_ui(name);
                self.ext_state.insert(name.to_string(), "disabled".into());
                self.push("extensions", json!({"name": name, "state": "disabled"}));
                Ok(json!({"name": name}))
            }
            "extension.reload" => {
                if !self.installed.get(name).is_some_and(|item| item.enabled) {
                    return Err("Rejected".into());
                }
                if self.extension_kind(name) == "service" {
                    self.restart_extension(name);
                }
                self.push("extensions", json!({"name": name, "state": "reloaded"}));
                Ok(json!({"name": name}))
            }
            _ => Err("Rejected".into()),
        }
    }

    /// Empty when the manifest is missing or broken.
    fn extension_kind(&self, name: &str) -> String {
        crate::extensions::read_manifest(&crate::extensions::installed_dir(&self.state_dir, name))
            .map(|manifest| manifest.kind)
            .unwrap_or_default()
    }

    pub fn boot_extensions(&mut self) {
        let names: Vec<String> = self
            .installed
            .iter()
            .filter(|(_, item)| item.enabled)
            .map(|(name, _)| name.clone())
            .collect();
        for name in names {
            if self.extension_kind(&name) == "service" {
                self.ext_state.insert(name.clone(), "starting".into());
                self.ext_jobs.push(ExtCmd::Start(name));
            }
        }
    }

    fn push(&mut self, kind: &str, body: Value) {
        self.next_event += 1;
        self.events.push(Event {
            id: self.next_event,
            kind: kind.to_string(),
            body,
        });
    }

    fn pane_with_block(&self, id: &str) -> Option<String> {
        self.lives.iter().find_map(|(pane, live)| {
            let rows = live.listed(None, None).ok()?;
            rows.iter()
                .any(|row| row.get("id").and_then(|value| value.as_str()) == Some(id))
                .then(|| pane.clone())
        })
    }

    fn pane_with_ask(&self, id: &str) -> Option<String> {
        self.lives.iter().find_map(|(pane, live)| {
            let Value::Array(rows) = live.asks_json() else {
                return None;
            };
            rows.iter()
                .any(|row| row.get("id").and_then(|value| value.as_str()) == Some(id))
                .then(|| pane.clone())
        })
    }

    fn pane_with_occupant(&self, name: &str) -> Option<String> {
        self.lives
            .iter()
            .find_map(|(pane, live)| live.occupant_row(name).map(|_| pane.clone()))
    }
}

/// `ssh` on `pane.create` or `pane.split`: absent, or a non-empty list of non-empty
/// strings, the ssh options then the destination.
fn ssh_param(params: &Value) -> Result<Option<Vec<String>>, ()> {
    let Some(value) = params.get("ssh").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let items = value
        .as_array()
        .filter(|items| !items.is_empty())
        .ok_or(())?;
    items
        .iter()
        .map(|item| {
            item.as_str()
                .filter(|arg| !arg.is_empty())
                .map(str::to_string)
                .ok_or(())
        })
        .collect::<Result<Vec<_>, ()>>()
        .map(Some)
}

/// `appearance`: absent is `None`, `dark` and `light` are known, anything else is an error.
fn appearance_param(params: &Value) -> Result<Option<bool>, &'static str> {
    match params.get("appearance").and_then(|value| value.as_str()) {
        None => Ok(None),
        Some("dark") => Ok(Some(true)),
        Some("light") => Ok(Some(false)),
        Some(_) => Err("Rejected"),
    }
}

fn credential() -> std::io::Result<String> {
    use std::io::Read;
    let mut bytes = [0; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

/// The clipboard text of an OSC 52 write in `bytes`.
fn osc52_text(bytes: &[u8]) -> Option<String> {
    let marker = b"\x1b]52;";
    let pos = bytes.windows(marker.len()).position(|w| w == marker)?;
    let rest = &bytes[pos + marker.len()..];
    let (end, _) = crate::blocks::osc_end(rest)?.ok()?;
    let semi = rest[..end].iter().position(|byte| *byte == b';')?;
    String::from_utf8(crate::base64_decode(&rest[semi + 1..end])?).ok()
}

fn matches_secret(input: &str, expected: &str) -> bool {
    // Length is public. Consume every byte even after a mismatch.
    input.len() == expected.len()
        && input
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |diff, (a, b)| diff | std::hint::black_box(a ^ b))
            == 0
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[test]
fn resume_after_prompt_only() {
    for (agent, command) in [
        ("claude", "claude --continue\r"),
        ("codex", "codex resume --last\r"),
        ("grok", "grok --continue\r"),
        ("opencode", "opencode --continue\r"),
        ("other", ""),
        ("", ""),
    ] {
        let mut old = Bus::open();
        let pane = old.primary().to_owned();
        old.lives.get_mut(&pane).unwrap().set_report_token("token");
        old.note_report(&pane, format!("token;{agent};working").as_bytes());
        old.note_report(&pane, b"wrong;codex;done");
        let path =
            std::env::temp_dir().join(format!("ptyra-resume-{}-{agent}", std::process::id()));
        let day = 86400;
        let shutdown = now_seconds() - 10 * day;
        old.save_shutdown(&path).unwrap();
        for action in ["Resume", "Skip", "type", "paste", "delayed", "expired"] {
            if matches!(action, "delayed" | "expired") {
                if !agent.is_empty() {
                    let age = if action == "expired" { 8 } else { 1 };
                    old.layout.remember(&pane, agent, shutdown - age * day);
                }
                std::fs::write(&path, old.layout.serialize_layout(Some(shutdown))).unwrap();
            }
            let saved = Layout::load(&path).unwrap();
            let mut bus = Bus::from_layout(saved);
            assert_eq!(bus.open_asks(), json!([]));
            bus.feed(&pane, b"\x1b]133;A\x07\x1b]133;B\x07");
            let asks = bus.open_asks();
            if command.is_empty() || action == "expired" {
                assert_eq!(asks, json!([]));
                continue;
            }
            assert_eq!(asks[0]["prompt"], format!("Resume {agent}?"));
            if action == "delayed" {
                continue;
            }
            let id = &asks[0]["id"];
            assert_eq!(id, &format!("resume-{pane}"));
            let (response, _) = bus.call_from(
                &json!({"id":1,"method":"view.attach","params":{"secret":bus.view_secret()}})
                    .to_string(),
                false,
                false,
                || true,
            );
            let view = serde_json::from_str::<Value>(&response).unwrap()["result"].clone();
            let mut params =
                json!({"client":view["id"],"token":view["token"],"id":id,"choice":action});
            let method = if matches!(action, "paste" | "type") {
                params[if action == "paste" { "paste" } else { "keys" }] = json!("x");
                "view.input"
            } else {
                "view.answer"
            };
            let req = json!({"id":2,"method":method,"params":params}).to_string();
            let (reply, bytes) = bus.call(&req, false, false);
            assert_eq!(bus.open_asks(), json!([]), "{reply} {view}");
            if method == "view.answer" {
                assert_eq!(
                    bytes,
                    if action == "Skip" { "" } else { command }.as_bytes()
                );
                assert!(bus.call(&req, false, false).1.is_empty());
            } else {
                assert!(bytes == b"x" || bus.pending_on(&pane) == "x");
            }
        }
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn an_extension_ask_leaves_the_prompt_usable() {
    for (extension, writes) in [(true, true), (false, false)] {
        for typed in [true, false] {
            let mut bus = Bus::open();
            let pane = bus.primary().to_owned();
            bus.feed(&pane, b"\x1b]133;A\x07\x1b]133;B\x07");
            if extension {
                let live = bus.lives.get_mut(&pane).unwrap();
                live.extension_ask("github", &pane, "Checks failed", vec!["Dismiss".into()]);
            } else {
                let ask = json!({"id":1,"method":"ask.open","params":{"pane":pane,"prompt":"ok?"}});
                bus.call(&ask.to_string(), false, false);
            }
            assert_eq!(bus.open_asks().as_array().unwrap().len(), 1);
            let wrote = if typed {
                let (view, _) = bus.call_from(
                    &json!({"id":2,"method":"view.attach","params":{"secret":bus.view_secret()}})
                        .to_string(),
                    false,
                    false,
                    || true,
                );
                let view = serde_json::from_str::<Value>(&view).unwrap()["result"].clone();
                let input = json!({"id":3,"method":"view.input",
                    "params":{"client":view["id"],"token":view["token"],"keys":"x"}});
                let (_, bytes) = bus.call(&input.to_string(), false, false);
                bytes == b"x" || bus.pending_on(&pane) == "x"
            } else {
                let run = json!({"id":2,"method":"block.run",
                    "params":{"pane":pane,"command":"true"}});
                let (reply, bytes) = bus.call(&run.to_string(), false, false);
                assert_eq!(reply.contains("Busy"), !writes, "{reply}");
                !bytes.is_empty()
            };
            assert_eq!(wrote, writes, "extension {extension}, typed {typed}");
            assert_eq!(bus.open_asks().as_array().unwrap().len(), 1);
        }
    }
}

#[test]
fn a_view_method_needs_a_token_the_extension_never_sees() {
    let mut bus = Bus::open();
    for (method, view_only) in [("x.act", true), ("x.read", false)] {
        let owner = "x".to_string();
        bus.claims.insert(method.into(), Claim { owner, view_only });
    }
    let attach = json!({"id":1,"method":"view.attach","params":{"secret":bus.view_secret()}});
    let (view, _) = bus.call_from(&attach.to_string(), false, false, || true);
    let view = serde_json::from_str::<Value>(&view).unwrap()["result"].clone();
    let call = |method: &str, params: Value| {
        bus.claimed_call(&json!({"id":2,"method":method,"params":params}).to_string())
            .unwrap()
    };
    for params in [
        Value::Null,
        json!({}),
        json!({"client":view["id"],"token":"guess"}),
        json!({"client":"none","token":view["token"]}),
    ] {
        let refused = call("x.act", params).err().unwrap();
        assert!(refused.contains("Rejected"), "{refused}");
    }
    let sent = call(
        "x.act",
        json!({"client":view["id"],"token":view["token"],"a":1}),
    )
    .ok()
    .unwrap();
    assert_eq!(sent.request["params"], json!({"a":1}));
    assert!(call("x.read", json!({})).is_ok());
}

#[test]
fn copy_reply_is_private_complete_and_view_only() {
    let mut bus = Bus::open();
    let pane = bus.primary().to_owned();
    bus.lives
        .get_mut(&pane)
        .unwrap()
        .set_report_token("copy-token");
    let call = |bus: &mut Bus, method: &str, params: Value| -> Value {
        let (response, bytes) = bus.call(
            &json!({"id":1,"method":method,"params":params}).to_string(),
            false,
            false,
        );
        assert!(bytes.is_empty());
        serde_json::from_str(&response).unwrap()
    };
    let (attached, _) = bus.call_from(
        &json!({"id":1,"method":"view.attach","params":{"secret":bus.view_secret()}}).to_string(),
        false,
        false,
        || true,
    );
    let view = serde_json::from_str::<Value>(&attached).unwrap()["result"].clone();
    let params = json!({"pane":pane,"client":view["id"],"token":view["token"]});
    assert_eq!(
        call(&mut bus, "pane.reply", json!({"pane":pane}))["error"]["message"],
        "Rejected"
    );
    assert_eq!(
        call(&mut bus, "pane.reply", params.clone())["error"]["message"],
        "NoReply"
    );
    let before = call(&mut bus, "view.frame", json!({"client":view["id"]}));
    let text = format!("**raw**\n{}", "界".repeat(199_992));
    assert_eq!(text.chars().count(), 200_000);
    let event = call(
        &mut bus,
        "agent.event",
        json!({"token":"copy-token","kind":"reply","text":text}),
    );
    assert!(event["result"]["id"].is_null());
    assert_eq!(
        call(&mut bus, "pane.reply", params.clone())["result"]["text"],
        text
    );
    assert!(bus.events.is_empty());
    let held = call(&mut bus, "view.frame", json!({"client":view["id"]}));
    assert_eq!(held["result"]["tree"][0]["reply"], true);
    assert_ne!(before["result"]["version"], held["result"]["version"]);
    assert!(!held.to_string().contains("**raw**"));
    call(
        &mut bus,
        "agent.event",
        json!({"token":"copy-token","kind":"reply","text":""}),
    );
    assert_eq!(
        call(&mut bus, "pane.reply", params.clone())["result"]["text"],
        text
    );
    call(
        &mut bus,
        "agent.event",
        json!({"token":"wrong","kind":"reply","text":"bad"}),
    );
    assert_eq!(
        call(&mut bus, "pane.reply", params.clone())["result"]["text"],
        text
    );
    call(
        &mut bus,
        "agent.event",
        json!({"token":"copy-token","kind":"reply","text":format!("{text}x")}),
    );
    assert_eq!(
        call(&mut bus, "pane.reply", params.clone())["error"]["message"],
        "NoReply"
    );
    let empty = call(&mut bus, "view.frame", json!({"client":view["id"]}));
    assert!(empty["result"]["tree"][0].get("reply").is_none());
    assert_ne!(held["result"]["version"], empty["result"]["version"]);
    assert!(bus.layout.set_remote(&pane, Some("chat")));
    call(
        &mut bus,
        "agent.event",
        json!({"token":"copy-token","kind":"reply","text":text}),
    );
    assert_eq!(
        bus.events.last().unwrap().body["text"],
        text.chars().take(12_000).collect::<String>()
    );
    assert_eq!(
        call(&mut bus, "pane.reply", params.clone())["result"]["text"],
        text
    );
    assert!(bus.layout.set_remote(&pane, None));
    for end in ["clear", "prompt", "process", "token", "close"] {
        bus.lives
            .get_mut(&pane)
            .unwrap()
            .apply_report(b"copy-token;claude;working");
        call(
            &mut bus,
            "agent.event",
            json!({"token":"copy-token","kind":"reply","text":end}),
        );
        assert_eq!(
            call(&mut bus, "pane.reply", params.clone())["result"]["text"],
            end
        );
        let live = bus.lives.get_mut(&pane).unwrap();
        match end {
            "clear" => {
                live.apply_report(b"copy-token;claude;clear");
            }
            "prompt" => {
                live.feed(b"\x1b]133;A\x07");
            }
            "process" => live.process_exited(),
            "close" => live.close_pane(),
            "token" => live.set_report_token("copy-token"),
            _ => unreachable!(),
        }
        assert_eq!(
            call(&mut bus, "pane.reply", params.clone())["error"]["message"],
            "NoReply",
            "{end}"
        );
    }
    call(
        &mut bus,
        "agent.event",
        json!({"token":"copy-token","kind":"reply","text":"late hook after close"}),
    );
    assert_eq!(
        call(&mut bus, "pane.reply", params)["error"]["message"],
        "NoReply"
    );
}
