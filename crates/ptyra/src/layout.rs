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
    pub title: Option<String>,
    pub tab_title: Option<String>,
    pub cwd: Option<String>,
    /// The destination of a pane the server started with ssh. Its `cwd` is not on this machine.
    pub ssh: Option<String>,
    /// Chat switch (M65, M66). The pane's chat, or none until a person picks one.
    pub remote: Option<String>,
    pub ended: bool,
    pub aborted: bool,
    pub tiles: Value,
}

/// Root direction of a tab's tiles (M42). `Right` lays groups out as columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Right,
    Below,
}

impl Dir {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "right" => Some(Self::Right),
            "below" => Some(Self::Below),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Below => "below",
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Right => Self::Below,
            Self::Below => Self::Right,
        }
    }
}

/// At most two groups of one or two panes. Empty groups are never stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tiles {
    pub dir: Dir,
    pub groups: Vec<Vec<String>>,
}

impl Tiles {
    fn to_value(&self) -> Value {
        json!({"dir": self.dir.as_str(), "groups": self.groups})
    }

    fn tiled_count(&self) -> usize {
        self.groups.iter().map(Vec::len).sum()
    }

    fn contains(&self, pane: &str) -> bool {
        self.groups
            .iter()
            .any(|group| group.iter().any(|id| id == pane))
    }

    fn group_of(&self, pane: &str) -> Option<usize> {
        self.groups
            .iter()
            .position(|group| group.iter().any(|id| id == pane))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitError {
    UnknownPane,
    Full,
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
    pub remote: Option<String>,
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
    /// Arrangement of at most four open panes (M42). `None` is a tab with none.
    tiles: Option<Tiles>,
}

struct Pane {
    branch: Option<String>,
    worktree: Option<String>,
    report: Option<(String, u64)>,
    title: Option<String>,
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
    remote: Option<String>,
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
            tiles: Some(Tiles {
                dir: Dir::Right,
                groups: vec![vec![pane.clone()]],
            }),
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
                "workspace_name": self.workspace_name(&tab.workspace),
                "title": tab.title,
                "tiles": tiles_value(tab.tiles.as_ref()),
            })).collect::<Vec<_>>(),
            "panes": self.panes.iter().filter(|pane| !pane.ended).map(|pane| json!({
                "id": pane.id,
                "tab": pane.tab,
                "title": pane.title,
                "zoomed": pane.zoomed,
                "host": pane.host,
                "branch": pane.branch, "worktree":pane.worktree,
                "ssh": pane.ssh.as_ref().and_then(|args| args.last()),
                "remote": pane.remote,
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

    pub fn remote(&self, id: &str) -> Option<&str> {
        self.panes
            .iter()
            .find(|pane| pane.id == id)
            .and_then(|pane| pane.remote.as_deref())
    }

    /// Sets the pane's chat. An ssh pane stays off. Returns false when the pane is missing, ssh, or the name is bad.
    pub fn set_remote(&mut self, id: &str, to: Option<&str>) -> bool {
        if to.is_some_and(|name| !chat_name_ok(name)) {
            return false;
        }
        let Some(pane) = self
            .panes
            .iter_mut()
            .find(|pane| pane.id == id && !pane.ended)
        else {
            return false;
        };
        if pane.ssh.is_some() {
            return false;
        }
        pane.remote = to.map(str::to_string);
        self.push();
        true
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

    /// The pane's last OSC 7. An ssh pane's directory is on the remote host, so it never
    /// becomes the local directory a restart starts in.
    pub fn locate(&mut self, pane: &str, host: Option<String>, cwd: Option<String>) {
        let Some(pane) = self
            .panes
            .iter_mut()
            .find(|item| item.id == pane && !item.ended)
        else {
            return;
        };
        pane.host = host;
        if let Some(cwd) = cwd.filter(|_| pane.ssh.is_none()) {
            pane.repo_root =
                discover_repo(Path::new(&cwd)).and_then(|path| path.to_str().map(str::to_string));
            pane.cwd = Some(cwd);
        }
    }

    pub fn split(&mut self, pane: &str, direction: &str) -> Option<String> {
        self.split_with(pane, direction, false)
    }

    pub fn split_with(&mut self, pane: &str, direction: &str, focus: bool) -> Option<String> {
        self.split_at(pane, direction, focus, None).ok()
    }

    pub(crate) fn accepts_split(&self, id: &str, direction: &str) -> bool {
        self.panes
            .iter()
            .find(|p| p.id == id && !p.ended)
            .is_some_and(|p| Dir::parse(direction).is_some_and(|d| self.can_split(&p.tab, id, d)))
    }

    pub(crate) fn remember(&mut self, pane: &str, name: &str, now: u64) {
        if let Some(p) = self.panes.iter_mut().find(|p| p.id == pane) {
            p.report = Some((name.to_owned(), now));
        }
    }

    fn expire_reports(&mut self, now: u64) {
        for p in &mut self.panes {
            if p.report
                .as_ref()
                .is_some_and(|(_, time)| now.saturating_sub(*time) > 7 * 86400)
            {
                p.report = None;
            }
        }
    }

    pub(crate) fn take_agent(&mut self, id: &str) -> Option<String> {
        self.panes
            .iter_mut()
            .find(|p| p.id == id)?
            .report
            .take()
            .map(|r| r.0)
    }

    pub(crate) fn mark_worktree(&mut self, id: &str, branch: String) {
        if let Some(p) = self.panes.iter_mut().find(|p| p.id == id) {
            p.worktree = p.cwd.clone();
            p.branch = Some(branch);
        }
    }

    pub fn split_at(
        &mut self,
        pane: &str,
        direction: &str,
        focus: bool,
        cwd: Option<PathBuf>,
    ) -> Result<String, SplitError> {
        let (workspace, tab, shell, integration) = {
            let pane = self
                .panes
                .iter()
                .find(|item| item.id == pane && !item.ended)
                .ok_or(SplitError::UnknownPane)?;
            (
                pane.workspace.clone(),
                pane.tab.clone(),
                pane.shell.clone(),
                pane.integration,
            )
        };
        let dir = Dir::parse(direction).ok_or(SplitError::Full)?;
        if !self.can_split(&tab, pane, dir) {
            return Err(SplitError::Full);
        }
        let id = self.mint("p");
        let made = self.make_pane(
            id.clone(),
            &workspace,
            &tab,
            shell.as_deref().unwrap_or(""),
            integration,
            cwd,
        );
        let index = self
            .panes
            .iter()
            .position(|item| item.id == pane)
            .unwrap_or(self.panes.len());
        self.panes.insert(index + 1, made);
        self.apply_split(&tab, pane, &id, dir);
        if focus {
            self.keyboard = Some(id.clone());
        }
        self.push();
        Ok(id)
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
        self.place(&tab, &id);
        self.push();
        Some(id)
    }

    pub fn pane_infos(&self) -> Vec<PaneInfo> {
        self.panes
            .iter()
            .map(|pane| PaneInfo {
                title: pane.title.clone(),
                id: pane.id.clone(),
                workspace: pane.workspace.clone(),
                tab: pane.tab.clone(),
                tab_title: self
                    .tabs
                    .iter()
                    .find(|tab| tab.id == pane.tab)
                    .and_then(|tab| tab.title.clone()),
                cwd: pane.cwd.clone(),
                ssh: pane.ssh.as_ref().and_then(|args| args.last().cloned()),
                remote: pane.remote.clone(),
                ended: pane.ended,
                aborted: pane.aborted,
                tiles: self.tiles_value(&pane.tab),
            })
            .collect()
    }

    pub fn mark_aborted(&mut self, id: &str) {
        let tab = self
            .panes
            .iter()
            .find(|pane| pane.id == id)
            .map(|pane| pane.tab.clone());
        if let Some(pane) = self.panes.iter_mut().find(|pane| pane.id == id) {
            pane.aborted = true;
        }
        if let Some(tab) = tab {
            self.remove_tiled(&tab, id);
            self.push();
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
        let tab = self.panes[index].tab.clone();
        if self.keyboard.as_deref() == Some(closed.as_str()) {
            self.keyboard = None;
        }
        self.remove_tiled(&tab, &closed);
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
            tiles: None,
        });
        self.push();
        Some(id)
    }

    pub fn rename_workspace(&mut self, id: &str, name: &str) -> bool {
        let Some(workspace) = self.workspaces.iter_mut().find(|w| w.id == id) else {
            return false;
        };
        workspace.name = name.to_owned();
        self.push();
        true
    }

    pub fn rename_pane(&mut self, pane: &str, title: &str) -> bool {
        let Some(item) = self.panes.iter_mut().find(|p| !p.ended && p.id == pane) else {
            return false;
        };
        item.title = Some(title.to_owned());
        self.push();
        true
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
        let dest = tab.to_string();
        let source = self
            .panes
            .iter()
            .find(|item| item.id == pane && !item.ended)?
            .tab
            .clone();
        self.remove_tiled(&source, pane);
        let pane_id = pane.to_string();
        let pane = self
            .panes
            .iter_mut()
            .find(|item| item.id == pane_id && !item.ended)?;
        pane.tab = dest.clone();
        pane.workspace = workspace;
        self.place(&dest, &pane_id);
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
        let already = self.panes.iter().any(|item| item.id == pane && item.zoomed);
        for item in &mut self.panes {
            if item.tab == tab && !item.ended {
                item.zoomed = !already && item.id == pane;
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
            title: None,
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
            branch: None,
            worktree: None,
            report: None,
            cwd: cwd_text,
            host: None,
            repo_root,
            ssh: None,
            remote: None,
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
        self.serialize_layout(None)
    }

    pub(crate) fn serialize_layout(&self, shutdown: Option<u64>) -> String {
        json!({
            "shutdown": shutdown,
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
                "tiles": tiles_value(item.tiles.as_ref()),
            })).collect::<Vec<_>>(),
            "panes": self.panes.iter().map(|pane| json!({
                "id": pane.id,
                "workspace": pane.workspace,
                "tab": pane.tab,
                "title": pane.title,
                "ended": pane.ended,
                "aborted": pane.aborted,
                "shell": pane.shell,
                "integration": pane.integration,
                "cwd": pane.cwd,
                "branch": pane.branch, "worktree":pane.worktree,
                "ssh": pane.ssh, "report":pane.report, "remote": pane.remote,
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
                    tiles: parse_tiles(item.get("tiles")),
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
            made.branch = pane["branch"].as_str().map(str::to_owned);
            made.report = serde_json::from_value(pane["report"].clone()).ok();
            made.worktree = pane["worktree"].as_str().map(str::to_owned);
            made.title = pane["title"].as_str().map(str::to_owned);
            made.ended = pane["ended"].as_bool().unwrap_or(false);
            made.ssh = pane["ssh"].as_array().map(|args| {
                args.iter()
                    .filter_map(|arg| arg.as_str().map(str::to_string))
                    .collect()
            });
            made.aborted = pane["aborted"].as_bool().unwrap_or(false);
            made.remote = saved_remote(&pane["remote"], made.ssh.is_none());
            layout.panes.push(made);
        }
        if let Some(tabs) = value["tabs"].as_array() {
            for item in tabs {
                let id = item["id"].as_str().unwrap_or("");
                if item.get("tiles").is_none() {
                    layout.rebuild_tiles(id);
                } else {
                    layout.sanitize_tiles(id);
                }
            }
        }
        if let Some(shutdown) = value["shutdown"].as_u64() {
            layout.expire_reports(shutdown);
        }
        Ok(layout)
    }

    fn tiles_value(&self, tab: &str) -> Value {
        self.tabs
            .iter()
            .find(|item| item.id == tab)
            .map(|item| tiles_value(item.tiles.as_ref()))
            .unwrap_or(Value::Null)
    }

    fn can_split(&self, tab: &str, pane: &str, dir: Dir) -> bool {
        let Some(tiles) = self
            .tabs
            .iter()
            .find(|item| item.id == tab)
            .and_then(|item| item.tiles.as_ref())
        else {
            return false;
        };
        if !tiles.contains(pane) {
            return false;
        }
        if tiles.tiled_count() == 1 {
            return true;
        }
        if dir == tiles.dir {
            tiles.groups.len() == 1
        } else {
            tiles
                .group_of(pane)
                .is_some_and(|index| tiles.groups[index].len() == 1)
        }
    }

    fn apply_split(&mut self, tab: &str, pane: &str, new: &str, dir: Dir) {
        let Some(item) = self.tabs.iter_mut().find(|item| item.id == tab) else {
            return;
        };
        let Some(tiles) = item.tiles.as_mut() else {
            return;
        };
        if tiles.tiled_count() == 1 {
            tiles.dir = dir;
            tiles.groups = vec![vec![pane.to_string()], vec![new.to_string()]];
            return;
        }
        if dir == tiles.dir {
            let index = tiles.group_of(pane).unwrap_or(0);
            tiles.groups.insert(index + 1, vec![new.to_string()]);
            return;
        }
        if let Some(index) = tiles.group_of(pane) {
            let group = &mut tiles.groups[index];
            let at = group
                .iter()
                .position(|id| id == pane)
                .unwrap_or(group.len());
            group.insert(at + 1, new.to_string());
        }
    }

    /// First free slot: right of a lone pane, then below the first group, then the second.
    fn place(&mut self, tab: &str, pane: &str) {
        let Some(item) = self.tabs.iter_mut().find(|item| item.id == tab) else {
            return;
        };
        match item.tiles.as_mut() {
            None => {
                item.tiles = Some(Tiles {
                    dir: Dir::Right,
                    groups: vec![vec![pane.to_string()]],
                });
            }
            Some(tiles) if tiles.tiled_count() >= 4 => {}
            Some(tiles) if tiles.tiled_count() == 1 => {
                tiles.dir = Dir::Right;
                tiles.groups.push(vec![pane.to_string()]);
            }
            Some(tiles) if tiles.groups.len() == 1 => {
                tiles.groups.push(vec![pane.to_string()]);
            }
            Some(tiles) if tiles.groups[0].len() == 1 => {
                tiles.groups[0].push(pane.to_string());
            }
            Some(tiles) if tiles.groups.get(1).is_some_and(|group| group.len() == 1) => {
                tiles.groups[1].push(pane.to_string());
            }
            Some(_) => {}
        }
    }

    fn remove_tiled(&mut self, tab: &str, pane: &str) {
        let Some(item) = self.tabs.iter_mut().find(|item| item.id == tab) else {
            return;
        };
        let Some(tiles) = item.tiles.as_mut() else {
            return;
        };
        for group in &mut tiles.groups {
            group.retain(|id| id != pane);
        }
        tiles.groups.retain(|group| !group.is_empty());
        if tiles.groups.is_empty() {
            item.tiles = None;
            return;
        }
        if tiles.groups.len() == 1 && tiles.groups[0].len() == 2 {
            let panes = tiles.groups[0].clone();
            tiles.dir = tiles.dir.other();
            tiles.groups = panes.into_iter().map(|id| vec![id]).collect();
        }
    }

    fn rebuild_tiles(&mut self, tab: &str) {
        if let Some(item) = self.tabs.iter_mut().find(|item| item.id == tab) {
            item.tiles = None;
        }
        let panes: Vec<String> = self
            .panes
            .iter()
            .filter(|pane| pane.tab == tab && !pane.ended && !pane.aborted)
            .map(|pane| pane.id.clone())
            .collect();
        for pane in panes {
            self.place(tab, &pane);
        }
    }

    fn sanitize_tiles(&mut self, tab: &str) {
        let live: Vec<String> = self
            .panes
            .iter()
            .filter(|pane| pane.tab == tab && !pane.ended && !pane.aborted)
            .map(|pane| pane.id.clone())
            .collect();
        let stale: Vec<String> = self
            .tabs
            .iter()
            .find(|item| item.id == tab)
            .and_then(|item| item.tiles.as_ref())
            .map(|tiles| {
                tiles
                    .groups
                    .iter()
                    .flatten()
                    .filter(|id| !live.iter().any(|pane| pane == *id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        for pane in stale {
            self.remove_tiled(tab, &pane);
        }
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
            remote: pane.remote.clone(),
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

fn tiles_value(tiles: Option<&Tiles>) -> Value {
    tiles.map(Tiles::to_value).unwrap_or(Value::Null)
}

fn parse_tiles(value: Option<&Value>) -> Option<Tiles> {
    let value = value?;
    if value.is_null() {
        return None;
    }
    let dir = Dir::parse(value["dir"].as_str().unwrap_or(""))?;
    let groups = value["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|group| {
            group
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| id.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .filter(|group| !group.is_empty())
        .collect::<Vec<_>>();
    if groups.is_empty() {
        None
    } else {
        Some(Tiles { dir, groups })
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

/// A chat name is `telegram` or `slack/<team id>` (M66).
pub(crate) fn chat_name_ok(name: &str) -> bool {
    let mut parts = name.split('/');
    let Some(ext) = parts.next() else {
        return false;
    };
    if !chat_part(ext, false) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(team) => parts.next().is_none() && chat_part(team, true),
    }
}

/// True when `to` is a chat of the extension named `ext`.
pub(crate) fn chat_belongs(to: &str, ext: &str) -> bool {
    chat_name_ok(to)
        && (to == ext
            || to
                .strip_prefix(ext)
                .is_some_and(|rest| rest.starts_with('/')))
}

fn chat_part(part: &str, team: bool) -> bool {
    let n = part.len();
    if n == 0 || n > 32 {
        return false;
    }
    part.bytes().all(|b| {
        if team {
            b.is_ascii_alphanumeric()
        } else {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
        }
    })
}

fn saved_remote(value: &Value, local: bool) -> Option<String> {
    if !local {
        return None;
    }
    if value.as_bool() == Some(true) {
        return Some("telegram".into());
    }
    value
        .as_str()
        .filter(|name| chat_name_ok(name))
        .map(str::to_string)
}
