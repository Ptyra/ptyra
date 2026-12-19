//! Workspace, tab, and pane identity. The server assigns ids and applies layout.
//! A missing pane id is not another client's focus.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

#[derive(Clone)]
pub struct LayoutState {
    pub panes: Vec<PaneBrief>,
}

#[derive(Clone)]
pub struct PaneBrief {
    pub id: String,
}

#[derive(Clone)]
pub struct PaneInfo {
    pub id: String,
    pub workspace: String,
    pub tab: String,
    pub tab_title: Option<String>,
    pub cwd: Option<String>,
    pub ended: bool,
    pub aborted: bool,
}

pub struct Record {
    pub id: String,
    pub ended: bool,
    pub aborted: bool,
    pub shell: Option<String>,
    pub integration: bool,
    pub cwd: Option<String>,
    pub host: Option<String>,
    pub repo_root: Option<String>,
    /// ssh options and destination for a pane the server reaches over ssh (M29).
    pub ssh: Option<Vec<String>>,
    pub tab: String,
    pub zoomed: bool,
    pub occupant: Option<String>,
    blocks: Vec<Mark>,
    asks: Vec<Mark>,
    waiters: Vec<Waiter>,
}

struct Mark {
    id: String,
    state: String,
}

struct Waiter {
    id: String,
    awake: bool,
}

impl Record {
    pub fn block(&self, id: &str) -> Option<&str> {
        self.blocks
            .iter()
            .find(|mark| mark.id == id)
            .map(|mark| mark.state.as_str())
    }

    pub fn ask(&self, id: &str) -> Option<&str> {
        self.asks
            .iter()
            .find(|mark| mark.id == id)
            .map(|mark| mark.state.as_str())
    }

    pub fn waiter_awake(&self, id: &str) -> bool {
        self.waiters
            .iter()
            .find(|waiter| waiter.id == id)
            .is_some_and(|waiter| waiter.awake)
    }
}

struct WorkspaceRec {
    id: String,
    name: String,
}

struct TabRec {
    id: String,
    workspace: String,
    /// Set by `tab.rename` (M35).
    title: Option<String>,
}

struct Pane {
    id: String,
    workspace: String,
    tab: String,
    ended: bool,
    aborted: bool,
    shell: Option<String>,
    integration: bool,
    cwd: Option<String>,
    host: Option<String>,
    repo_root: Option<String>,
    ssh: Option<Vec<String>>,
    zoomed: bool,
    occupant: Option<String>,
    blocks: Vec<Mark>,
    asks: Vec<Mark>,
    waiters: Vec<Waiter>,
}

pub struct Layout {
    next: u64,
    socket: String,
    workspaces: Vec<WorkspaceRec>,
    tabs: Vec<TabRec>,
    panes: Vec<Pane>,
    keyboard: Option<String>,
    updates: Vec<LayoutState>,
}

impl Layout {
    /// `integration` is true when this process is a local shell the server starts.
    pub fn open(shell: &str, socket: &str, cwd: Option<PathBuf>, integration: bool) -> Self {
        Self::open_at(shell, socket, cwd, integration, 1)
    }

    pub(crate) fn restart(self, shell: &str, socket: &str, cwd: Option<PathBuf>) -> Self {
        Self::open_at(shell, socket, cwd, true, self.next)
    }

    fn open_at(
        shell: &str,
        socket: &str,
        cwd: Option<PathBuf>,
        integration: bool,
        next: u64,
    ) -> Self {
        let mut layout = Self {
            next,
            socket: socket.to_string(),
            workspaces: Vec::new(),
            tabs: Vec::new(),
            panes: Vec::new(),
            keyboard: None,
            updates: Vec::new(),
        };
        let workspace = layout.mint("w");
        let tab = layout.mint("t");
        let pane = layout.mint("p");
        layout.workspaces.push(WorkspaceRec {
            id: workspace.clone(),
            name: "local".to_string(),
        });
        layout.tabs.push(TabRec {
            id: tab.clone(),
            workspace: workspace.clone(),
            title: None,
        });
        let made = layout.make_pane(pane.clone(), &workspace, &tab, shell, integration, cwd);
        layout.panes.push(made);
        layout.keyboard = Some(pane);
        layout.push();
        layout
    }

    pub fn workspace(&self) -> &str {
        &self.workspaces[0].id
    }

    pub fn tab(&self) -> &str {
        &self.tabs[0].id
    }

    pub fn pane(&self) -> &str {
        &self.panes[0].id
    }

    pub fn keyboard(&self) -> Option<&str> {
        self.keyboard.as_deref()
    }

    pub fn focus_pane(&mut self, pane: &str) -> bool {
        if !self.panes.iter().any(|item| item.id == pane && !item.ended) {
            return false;
        }
        self.keyboard = Some(pane.to_string());
        self.push();
        true
    }

    pub fn tree(&self) -> Value {
        json!({
            "keyboard": self.keyboard,
            "tabs": self.tabs.iter().map(|tab| json!({
                "id": tab.id,
                "workspace": tab.workspace,
                "title": tab.title,
            })).collect::<Vec<_>>(),
            "panes": self.panes.iter().filter(|pane| !pane.ended).map(|pane| json!({
                "id": pane.id,
                "tab": pane.tab,
                "zoomed": pane.zoomed,
            })).collect::<Vec<_>>(),
        })
    }

    pub fn spawn_env(&self, pane: &str) -> HashMap<String, String> {
        let Some(pane) = self.panes.iter().find(|item| item.id == pane) else {
            return HashMap::new();
        };
        HashMap::from([
            ("PTYRA_WORKSPACE_ID".to_string(), pane.workspace.clone()),
            ("PTYRA_TAB_ID".to_string(), pane.tab.clone()),
            ("PTYRA_PANE_ID".to_string(), pane.id.clone()),
            ("PTYRA_SOCKET".to_string(), self.socket.clone()),
        ])
    }

    /// `None` is not the keyboard pane. The caller has to name an id.
    #[allow(clippy::result_unit_err)] // the caller maps every failure to `UnknownPane`
    pub fn address(&self, id: Option<&str>) -> Result<Record, ()> {
        let Some(id) = id else {
            return Err(());
        };
        self.record(id).ok_or(())
    }

    /// Marks a pane as reached over ssh. The next spawn runs `ssh` with these args.
    pub fn set_ssh(&mut self, id: &str, args: Vec<String>) {
        if let Some(pane) = self.panes.iter_mut().find(|pane| pane.id == id) {
            pane.ssh = Some(args);
        }
    }

    pub fn record(&self, id: &str) -> Option<Record> {
        self.panes
            .iter()
            .find(|pane| pane.id == id)
            .map(Record::from)
    }

    pub fn state(&self) -> LayoutState {
        self.snapshot()
    }

    pub fn updates(&self) -> &[LayoutState] {
        &self.updates
    }

    pub fn locate(&mut self, pane: &str, url: &str) {
        let Some(pane) = self
            .panes
            .iter_mut()
            .find(|item| item.id == pane && !item.ended)
        else {
            return;
        };
        pane.host = host_of(url);
        if let Some(cwd) = cwd_of(url) {
            pane.repo_root =
                discover_repo(Path::new(&cwd)).and_then(|path| path.to_str().map(str::to_string));
            pane.cwd = Some(cwd);
        }
    }

    pub fn split(&mut self, pane: &str, direction: &str) -> Option<String> {
        self.split_with(pane, direction, false)
    }

    pub fn split_with(&mut self, pane: &str, direction: &str, focus: bool) -> Option<String> {
        self.split_at(pane, direction, focus, None)
    }

    pub fn split_at(
        &mut self,
        pane: &str,
        _direction: &str,
        focus: bool,
        cwd: Option<PathBuf>,
    ) -> Option<String> {
        let (workspace, tab, shell, integration) = {
            let pane = self
                .panes
                .iter()
                .find(|item| item.id == pane && !item.ended)?;
            (
                pane.workspace.clone(),
                pane.tab.clone(),
                pane.shell.clone(),
                pane.integration,
            )
        };
        let id = self.mint("p");
        self.panes.push(self.make_pane(
            id.clone(),
            &workspace,
            &tab,
            shell.as_deref().unwrap_or(""),
            integration,
            cwd,
        ));
        if focus {
            self.keyboard = Some(id.clone());
        }
        self.push();
        Some(id)
    }

    /// A new pane in the current workspace. The keyboard stays where it is.
    pub fn create_pane(&mut self, cwd: Option<PathBuf>) -> Option<String> {
        let workspace = self.workspaces.first()?.id.clone();
        let tab = self
            .tabs
            .iter()
            .find(|tab| tab.workspace == workspace)?
            .id
            .clone();
        let (shell, integration) = self
            .panes
            .iter()
            .find(|pane| !pane.ended)
            .map(|pane| (pane.shell.clone(), pane.integration))
            .unwrap_or((None, true));
        let id = self.mint("p");
        self.panes.push(self.make_pane(
            id.clone(),
            &workspace,
            &tab,
            shell.as_deref().unwrap_or(""),
            integration,
            cwd,
        ));
        self.push();
        Some(id)
    }

    pub fn pane_infos(&self) -> Vec<PaneInfo> {
        self.panes
            .iter()
            .map(|pane| PaneInfo {
                id: pane.id.clone(),
                workspace: pane.workspace.clone(),
                tab: pane.tab.clone(),
                tab_title: self
                    .tabs
                    .iter()
                    .find(|tab| tab.id == pane.tab)
                    .and_then(|tab| tab.title.clone()),
                cwd: pane.cwd.clone(),
                ended: pane.ended,
                aborted: pane.aborted,
            })
            .collect()
    }

    pub fn mark_aborted(&mut self, id: &str) {
        if let Some(pane) = self.panes.iter_mut().find(|pane| pane.id == id) {
            pane.aborted = true;
        }
    }

    pub fn retarget(&mut self, socket: &str) {
        self.socket = socket.to_string();
    }

    pub fn workspace_infos(&self) -> Vec<(String, String)> {
        self.workspaces
            .iter()
            .map(|workspace| (workspace.id.clone(), workspace.name.clone()))
            .collect()
    }

    pub fn close(&mut self, pane: &str) {
        let Some(index) = self
            .panes
            .iter()
            .position(|item| item.id == pane && !item.ended)
        else {
            return;
        };
        {
            let pane = &mut self.panes[index];
            pane.ended = true;
            for block in &mut pane.blocks {
                if block.state != "finished" && block.state != "aborted" {
                    block.state = "aborted".to_string();
                }
            }
            for ask in &mut pane.asks {
                if ask.state == "open" {
                    ask.state = "cancelled".to_string();
                }
            }
            pane.occupant = None;
            for waiter in &mut pane.waiters {
                waiter.awake = true;
            }
        }
        let closed = self.panes[index].id.clone();
        if self.keyboard.as_deref() == Some(closed.as_str()) {
            self.keyboard = None;
        }
        self.push();
    }

    pub fn workspace_name(&self, id: &str) -> Option<&str> {
        self.workspaces
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.name.as_str())
    }

    pub fn new_tab(&mut self, workspace: &str) -> Option<String> {
        if !self.workspaces.iter().any(|item| item.id == workspace) {
            return None;
        }
        let id = self.mint("t");
        self.tabs.push(TabRec {
            id: id.clone(),
            workspace: workspace.to_string(),
            title: None,
        });
        self.push();
        Some(id)
    }

    /// `tab.rename` (M35). `false` for an unknown tab.
    pub fn rename_tab(&mut self, tab: &str, title: &str) -> bool {
        let Some(item) = self.tabs.iter_mut().find(|item| item.id == tab) else {
            return false;
        };
        item.title = Some(title.to_string());
        self.push();
        true
    }

    pub fn new_workspace(&mut self, name: &str) -> String {
        let id = self.mint("w");
        self.workspaces.push(WorkspaceRec {
            id: id.clone(),
            name: name.to_string(),
        });
        self.push();
        id
    }

    pub fn move_pane(&mut self, pane: &str, tab: &str) -> Option<()> {
        let workspace = self
            .tabs
            .iter()
            .find(|item| item.id == tab)?
            .workspace
            .clone();
        let tab = tab.to_string();
        let pane = self
            .panes
            .iter_mut()
            .find(|item| item.id == pane && !item.ended)?;
        pane.tab = tab;
        pane.workspace = workspace;
        self.push();
        Some(())
    }

    pub fn zoom(&mut self, pane: &str) -> Option<()> {
        let tab = self
            .panes
            .iter()
            .find(|item| item.id == pane && !item.ended)?
            .tab
            .clone();
        for item in &mut self.panes {
            if item.tab == tab && !item.ended {
                item.zoomed = item.id == pane;
            }
        }
        self.push();
        Some(())
    }

    pub fn note_block(&mut self, pane: &str, id: &str, state: &str) {
        if let Some(pane) = self
            .panes
            .iter_mut()
            .find(|item| item.id == pane && !item.ended)
        {
            pane.blocks.push(Mark {
                id: id.to_string(),
                state: state.to_string(),
            });
        }
    }

    pub fn note_ask(&mut self, pane: &str, id: &str) {
        if let Some(pane) = self
            .panes
            .iter_mut()
            .find(|item| item.id == pane && !item.ended)
        {
            pane.asks.push(Mark {
                id: id.to_string(),
                state: "open".to_string(),
            });
        }
    }

    pub fn note_occupant(&mut self, pane: &str, name: &str) {
        if let Some(pane) = self
            .panes
            .iter_mut()
            .find(|item| item.id == pane && !item.ended)
        {
            pane.occupant = Some(name.to_string());
        }
    }

    pub fn note_waiter(&mut self, pane: &str, id: &str) {
        if let Some(pane) = self
            .panes
            .iter_mut()
            .find(|item| item.id == pane && !item.ended)
        {
            pane.waiters.push(Waiter {
                id: id.to_string(),
                awake: false,
            });
        }
    }

    fn make_pane(
        &self,
        id: String,
        workspace: &str,
        tab: &str,
        shell: &str,
        integration: bool,
        cwd: Option<PathBuf>,
    ) -> Pane {
        let cwd_text = cwd
            .as_ref()
            .and_then(|path| path.to_str().map(str::to_string));
        let repo_root = cwd
            .as_ref()
            .and_then(|path| discover_repo(path))
            .and_then(|path| path.to_str().map(str::to_string));
        Pane {
            id,
            workspace: workspace.to_string(),
            tab: tab.to_string(),
            ended: false,
            aborted: false,
            shell: if shell.is_empty() {
                None
            } else {
                Some(shell.to_string())
            },
            integration,
            cwd: cwd_text,
            host: None,
            repo_root,
            ssh: None,
            zoomed: false,
            occupant: None,
            blocks: Vec::new(),
            asks: Vec::new(),
            waiters: Vec::new(),
        }
    }

    fn mint(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}{}", self.next);
        self.next += 1;
        id
    }

    fn snapshot(&self) -> LayoutState {
        LayoutState {
            panes: self
                .panes
                .iter()
                .map(|pane| PaneBrief {
                    id: pane.id.clone(),
                })
                .collect(),
        }
    }

    fn push(&mut self) {
        let state = self.snapshot();
        self.updates.push(state);
    }

    /// Writes the workspace tree, including the shell and cwd a later start uses.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        fs::write(path, self.to_json())
    }

    /// The tree as `save` writes it.
    pub fn to_json(&self) -> String {
        json!({
            "next": self.next,
            "socket": self.socket,
            "keyboard": self.keyboard,
            "workspaces": self.workspaces.iter().map(|item| json!({
                "id": item.id,
                "name": item.name,
            })).collect::<Vec<_>>(),
            "tabs": self.tabs.iter().map(|item| json!({
                "id": item.id,
                "workspace": item.workspace,
                "title": item.title,
            })).collect::<Vec<_>>(),
            "panes": self.panes.iter().map(|pane| json!({
                "id": pane.id,
                "workspace": pane.workspace,
                "tab": pane.tab,
                "ended": pane.ended,
                "aborted": pane.aborted,
                "shell": pane.shell,
                "integration": pane.integration,
                "cwd": pane.cwd,
                "ssh": pane.ssh,
            })).collect::<Vec<_>>(),
        })
        .to_string()
    }

    /// Reads a saved tree. The caller starts a process for each open pane.
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let text = fs::read_to_string(path)?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        let mut layout = Self {
            next: value["next"].as_u64().unwrap_or(1),
            socket: value["socket"].as_str().unwrap_or("").to_string(),
            workspaces: value["workspaces"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|item| WorkspaceRec {
                    id: item["id"].as_str().unwrap_or("").to_string(),
                    name: item["name"].as_str().unwrap_or("").to_string(),
                })
                .collect(),
            tabs: value["tabs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|item| TabRec {
                    id: item["id"].as_str().unwrap_or("").to_string(),
                    workspace: item["workspace"].as_str().unwrap_or("").to_string(),
                    title: item["title"].as_str().map(str::to_string),
                })
                .collect(),
            panes: Vec::new(),
            keyboard: value["keyboard"].as_str().map(str::to_string),
            updates: Vec::new(),
        };
        let panes = value["panes"].as_array().cloned().unwrap_or_default();
        for pane in panes {
            let cwd = pane["cwd"].as_str().map(PathBuf::from);
            let shell = pane["shell"].as_str().unwrap_or("");
            let mut made = layout.make_pane(
                pane["id"].as_str().unwrap_or("").to_string(),
                pane["workspace"].as_str().unwrap_or(""),
                pane["tab"].as_str().unwrap_or(""),
                shell,
                pane["integration"].as_bool().unwrap_or(false),
                cwd,
            );
            made.ended = pane["ended"].as_bool().unwrap_or(false);
            made.ssh = pane["ssh"].as_array().map(|args| {
                args.iter()
                    .filter_map(|arg| arg.as_str().map(str::to_string))
                    .collect()
            });
            made.aborted = pane["aborted"].as_bool().unwrap_or(false);
            layout.panes.push(made);
        }
        Ok(layout)
    }
}

impl From<&Pane> for Record {
    fn from(pane: &Pane) -> Self {
        Self {
            id: pane.id.clone(),
            ended: pane.ended,
            aborted: pane.aborted,
            shell: pane.shell.clone(),
            integration: pane.integration,
            cwd: pane.cwd.clone(),
            host: pane.host.clone(),
            repo_root: pane.repo_root.clone(),
            ssh: pane.ssh.clone(),
            tab: pane.tab.clone(),
            zoomed: pane.zoomed,
            occupant: pane.occupant.clone(),
            blocks: pane
                .blocks
                .iter()
                .map(|mark| Mark {
                    id: mark.id.clone(),
                    state: mark.state.clone(),
                })
                .collect(),
            asks: pane
                .asks
                .iter()
                .map(|mark| Mark {
                    id: mark.id.clone(),
                    state: mark.state.clone(),
                })
                .collect(),
            waiters: pane
                .waiters
                .iter()
                .map(|waiter| Waiter {
                    id: waiter.id.clone(),
                    awake: waiter.awake,
                })
                .collect(),
        }
    }
}

fn discover_repo(start: &Path) -> Option<PathBuf> {
    let mut dir = start.to_path_buf();
    loop {
        if dir.join(".git").exists() {
            return Some(dir);
        }
        if !dir.pop() {
            return None;
        }
    }
}

fn cwd_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let index = rest.find('/')?;
    let path = &rest[index..];
    if path.is_empty() {
        None
    } else {
        Some(path.to_string())
    }
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}
