//! Workspace tree and the default notification set.

use std::collections::{HashMap, HashSet};

/// One pane in the workspace tree.
#[derive(Debug, PartialEq, Eq)]
pub struct TreePane {
    pub workspace: String,
    pub id: String,
    pub occupants: Vec<String>,
    pub states: Vec<String>,
    pub prompts: Vec<Option<String>>,
    pub exit_code: Option<i32>,
    pub failed: bool,
}

/// An ask the human can answer without focusing the pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskRow {
    pub id: String,
    pub pane: String,
    pub occupant: String,
    pub prompt: String,
}

/// The three events a human client hears by default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    AskOpened,
    BlockFailed,
    OccupantDone,
}

struct Slot {
    workspace: String,
    id: String,
    occupants: Vec<String>,
    states: Vec<String>,
    exit_code: Option<i32>,
}

struct Ask {
    id: String,
    pane: String,
    occupant: String,
    prompt: String,
}

struct Watcher {
    seen: HashSet<String>,
    notices: Vec<Notice>,
}

/// Panes, occupants, and per-client notices.
pub struct Workspace {
    panes: Vec<Slot>,
    asks: Vec<Ask>,
    next_ask: u64,
    watchers: HashMap<String, Watcher>,
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

impl Workspace {
    pub fn new() -> Self {
        Self {
            panes: Vec::new(),
            asks: Vec::new(),
            next_ask: 1,
            watchers: HashMap::new(),
        }
    }

    pub fn watch(&mut self, client: &str) {
        self.watchers.entry(client.to_string()).or_insert(Watcher {
            seen: HashSet::new(),
            notices: Vec::new(),
        });
    }

    pub fn add_pane(&mut self, id: &str) {
        self.panes.push(Slot {
            workspace: "w1".to_string(),
            id: id.to_string(),
            occupants: Vec::new(),
            states: Vec::new(),
            exit_code: None,
        });
    }

    pub fn add_occupant(&mut self, pane: &str, name: &str) {
        if let Some(slot) = self.panes.iter_mut().find(|slot| slot.id == pane) {
            slot.occupants.push(name.to_string());
            slot.states.push("unknown".to_string());
        }
    }

    /// `working`, `idle`, and `done` are stored as reported. Anything else,
    /// including `blocked`, stays `unknown` until an ask is open.
    pub fn report_state(&mut self, pane: &str, name: &str, state: &str) {
        let shown = match state {
            "working" | "idle" | "done" => state.to_string(),
            _ => "unknown".to_string(),
        };
        if let Some(slot) = self.panes.iter_mut().find(|slot| slot.id == pane) {
            if let Some(index) = slot.occupants.iter().position(|item| item == name) {
                slot.states[index] = shown;
            }
        }
    }

    pub fn open_ask_for(&mut self, pane: &str, occupant: &str, prompt: &str) -> String {
        let id = self.next_ask.to_string();
        self.next_ask += 1;
        self.asks.push(Ask {
            id: id.clone(),
            pane: pane.to_string(),
            occupant: occupant.to_string(),
            prompt: prompt.to_string(),
        });
        self.push(Notice::AskOpened);
        id
    }

    pub fn asks(&self) -> Vec<AskRow> {
        self.asks
            .iter()
            .map(|ask| AskRow {
                id: ask.id.clone(),
                pane: ask.pane.clone(),
                occupant: ask.occupant.clone(),
                prompt: ask.prompt.clone(),
            })
            .collect()
    }

    pub fn answer(&mut self, id: &str) -> bool {
        self.remove_ask(id)
    }

    pub fn cancel(&mut self, id: &str) -> bool {
        self.remove_ask(id)
    }

    /// Scrolling the pane does not dismiss an open ask.
    pub fn note_scroll(&mut self) {}

    pub fn finish(&mut self, pane: &str, exit_code: i32) {
        if let Some(slot) = self.panes.iter_mut().find(|slot| slot.id == pane) {
            slot.exit_code = Some(exit_code);
        }
        if exit_code != 0 {
            self.push(Notice::BlockFailed);
        }
    }

    pub fn open_ask(&mut self) {
        self.push(Notice::AskOpened);
    }

    pub fn occupant_done(&mut self, name: &str) {
        for watcher in self.watchers.values_mut() {
            if !watcher.seen.contains(name) {
                watcher.notices.push(Notice::OccupantDone);
            }
        }
    }

    /// A line of output is not a notification.
    pub fn output_line(&mut self) {}

    /// Looking at the pane clears the unseen-done notice for that client only.
    pub fn look(&mut self, client: &str) {
        let names: Vec<String> = self
            .panes
            .iter()
            .flat_map(|slot| slot.occupants.iter().cloned())
            .collect();
        let Some(watcher) = self.watchers.get_mut(client) else {
            return;
        };
        watcher.seen.extend(names);
        watcher
            .notices
            .retain(|notice| *notice != Notice::OccupantDone);
    }

    pub fn notices(&self, client: &str) -> &[Notice] {
        self.watchers
            .get(client)
            .map(|watcher| watcher.notices.as_slice())
            .unwrap_or(&[])
    }

    pub fn tree(&self) -> Vec<TreePane> {
        self.panes
            .iter()
            .map(|slot| {
                let states = slot
                    .occupants
                    .iter()
                    .zip(slot.states.iter())
                    .map(|(name, state)| {
                        if self.ask_for(&slot.id, name).is_some() {
                            "blocked".to_string()
                        } else {
                            state.clone()
                        }
                    })
                    .collect();
                let prompts = slot
                    .occupants
                    .iter()
                    .map(|name| self.ask_for(&slot.id, name).map(|ask| ask.prompt.clone()))
                    .collect();
                TreePane {
                    workspace: slot.workspace.clone(),
                    id: slot.id.clone(),
                    occupants: slot.occupants.clone(),
                    states,
                    prompts,
                    exit_code: slot.exit_code,
                    failed: slot.exit_code.is_some_and(|code| code != 0),
                }
            })
            .collect()
    }

    fn ask_for(&self, pane: &str, occupant: &str) -> Option<&Ask> {
        self.asks
            .iter()
            .find(|ask| ask.pane == pane && ask.occupant == occupant)
    }

    fn remove_ask(&mut self, id: &str) -> bool {
        let before = self.asks.len();
        self.asks.retain(|ask| ask.id != id);
        self.asks.len() != before
    }

    fn push(&mut self, notice: Notice) {
        for watcher in self.watchers.values_mut() {
            watcher.notices.push(notice.clone());
        }
    }
}
