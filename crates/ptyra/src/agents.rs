//! Occupants, asks, and waits. State is what the agent client reported.
//! `blocked` is derived from an open ask. Screen text does not finish a wait.

use std::collections::{HashMap, HashSet};
use std::process::{Child, Command, Stdio};

/// A name or a missing occupant.
#[derive(Debug, PartialEq, Eq)]
pub struct Reject;

/// What a client is allowed to see for one occupant.
#[derive(Debug, PartialEq, Eq)]
pub struct OccupantInfo {
    pub name: String,
    pub state: String,
}

struct Live {
    name: String,
    reported: String,
    child: Child,
}

struct Ask {
    occupant: Option<String>,
    open: bool,
    answer: Option<String>,
}

struct Wait {
    block_id: String,
    status: &'static str,
}

struct Badge {
    seen: bool,
    failed: bool,
}

pub struct Agents {
    occupants: Vec<Live>,
    asks: Vec<Ask>,
    waits: Vec<Wait>,
    acks: HashSet<String>,
    badges: HashMap<String, Badge>,
}

impl Agents {
    pub fn new() -> Self {
        Self {
            occupants: Vec::new(),
            asks: Vec::new(),
            waits: Vec::new(),
            acks: HashSet::new(),
            badges: HashMap::new(),
        }
    }

    pub fn start(&mut self, name: &str, command: &str) -> Result<(), Reject> {
        if !valid_name(name) || self.occupants.iter().any(|live| live.name == name) {
            return Err(Reject);
        }
        let child = Command::new("sh")
            .arg("-c")
            .arg(command)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Reject)?;
        self.occupants.push(Live {
            name: name.to_string(),
            reported: "unknown".to_string(),
            child,
        });
        Ok(())
    }

    pub fn wait_exit(&mut self, name: &str) {
        if let Some(live) = self.occupants.iter_mut().find(|live| live.name == name) {
            let _ = live.child.kill();
            let _ = live.child.wait();
        }
        self.reap();
    }

    /// Drops occupants whose process has already exited.
    pub fn reap(&mut self) {
        self.occupants
            .retain_mut(|live| matches!(live.child.try_wait(), Ok(None)));
    }

    pub fn occupant(&self, name: &str) -> Option<OccupantInfo> {
        let live = self.occupants.iter().find(|live| live.name == name)?;
        let blocked = self
            .asks
            .iter()
            .any(|ask| ask.open && ask.occupant.as_deref() == Some(name));
        let state = if blocked {
            "blocked".to_string()
        } else {
            live.reported.clone()
        };
        Some(OccupantInfo {
            name: live.name.clone(),
            state,
        })
    }

    pub fn report(&mut self, name: &str, state: &str) -> Result<(), Reject> {
        let Some(live) = self.occupants.iter_mut().find(|live| live.name == name) else {
            return Err(Reject);
        };
        live.reported = match state {
            "working" | "idle" | "done" => state.to_string(),
            _ => "unknown".to_string(),
        };
        Ok(())
    }

    pub fn open_ask(&mut self, occupant: Option<&str>) {
        self.asks.push(Ask {
            occupant: occupant.map(str::to_string),
            open: true,
            answer: None,
        });
    }

    pub fn ask_is_open(&self) -> bool {
        self.asks.iter().any(|ask| ask.open)
    }

    pub fn answer(&mut self, choice: &str) -> Result<(), Reject> {
        let Some(ask) = self.asks.iter_mut().find(|ask| ask.open) else {
            return Err(Reject);
        };
        ask.open = false;
        ask.answer = Some(choice.to_string());
        Ok(())
    }

    pub fn answer_of(&self) -> Option<&str> {
        self.asks.iter().rev().find_map(|ask| ask.answer.as_deref())
    }

    pub fn arm_wait(&mut self, block_id: &str) {
        self.waits.push(Wait {
            block_id: block_id.to_string(),
            status: "pending",
        });
    }

    pub fn ack(&mut self, block_id: &str) {
        self.acks.insert(block_id.to_string());
    }

    pub fn timeout(&mut self, block_id: &str) {
        if let Some(wait) = self.waits.iter_mut().find(|wait| wait.block_id == block_id) {
            if wait.status == "pending" {
                wait.status = "timeout";
            }
        }
    }

    /// `finished` is the block's shell marker. An ack of this id also completes
    /// the wait. A timeout stays a timeout.
    pub fn wait_state(&mut self, block_id: &str, finished: bool) -> &'static str {
        let acked = self.acks.contains(block_id);
        let Some(wait) = self.waits.iter_mut().find(|wait| wait.block_id == block_id) else {
            return "pending";
        };
        if wait.status == "pending" && (finished || acked) {
            wait.status = "done";
        }
        wait.status
    }

    pub fn watch(&mut self, client: &str) {
        self.badges.entry(client.to_string()).or_insert(Badge {
            seen: false,
            failed: false,
        });
    }

    pub fn note_failure(&mut self) {
        for badge in self.badges.values_mut() {
            badge.seen = false;
            badge.failed = true;
        }
    }

    pub fn look(&mut self, client: &str) {
        if let Some(badge) = self.badges.get_mut(client) {
            badge.seen = true;
            badge.failed = false;
        }
    }

    /// `(seen, failed)` for that client.
    pub fn badge(&self, client: &str) -> (bool, bool) {
        self.badges
            .get(client)
            .map(|badge| (badge.seen, badge.failed))
            .unwrap_or((false, false))
    }
}

impl Drop for Agents {
    fn drop(&mut self) {
        for live in &mut self.occupants {
            let _ = live.child.kill();
            let _ = live.child.wait();
        }
    }
}

pub(crate) fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 32 {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes[1..].iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_' || *byte == b'-'
    })
}
