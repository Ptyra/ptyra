//! Pairing, pane matching, held messages, and wording. No chat-network names.

use serde_json::Value;
use std::collections::HashMap;

const PAIR_SECS: u64 = 10 * 60;
const HOLD_SECS: u64 = 12 * 60 * 60;
const START_SECS: u64 = 10;
const REPLY_CAP: usize = 12_000;
const WRONG_CAP: u32 = 5;
const RETRY_SECS: u64 = 1;
const TEXT_CAP: usize = 8_000;
const TEXT_RULE: &str = "Messages cannot start with / or !, and can be up to 8,000 characters.";

#[derive(Clone, Debug)]
pub struct Style {
    pub chat: String,
    pub prefix: &'static str,
    pub say_cap: usize,
    pub ask_cap: usize,
}

#[derive(Clone, Debug)]
pub struct Pane {
    pub id: String,
    pub title: Option<String>,
    pub agent: Option<String>,
    pub state: Option<String>,
    pub chat: Option<String>,
    pub ssh: bool,
}

#[derive(Clone, Debug)]
pub enum In {
    Text {
        from: String,
        text: String,
        reply_to: Option<String>,
    },
    Tap {
        from: String,
        id: String,
        allow: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Say {
        text: String,
        pane: Option<String>,
    },
    Ask {
        pane: String,
        id: String,
        text: String,
    },
    #[allow(dead_code)]
    Close {
        id: String,
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    Send { pane: String, text: String },
    Decide { id: String, allow: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub out: Vec<Out>,
    pub calls: Vec<Call>,
}

struct Pairing {
    code: String,
    started: u64,
    wrong: u32,
}

struct Held {
    text: String,
    at: u64,
    last_try: u64,
}

struct Watch {
    agent: String,
    at: u64,
}

pub struct Core {
    style: Style,
    panes: Vec<Pane>,
    paired: Option<String>,
    pairing: Option<Pairing>,
    held: HashMap<String, Held>,
    replies: HashMap<String, String>,
    watches: HashMap<String, Watch>,
    pending: HashMap<String, String>,
    notes: Vec<Out>,
    mute: bool,
    pairing_error: Option<String>,
    restart_held: Vec<String>,
}

impl Core {
    pub fn new(style: Style) -> Self {
        Self {
            style,
            panes: Vec::new(),
            paired: None,
            pairing: None,
            held: HashMap::new(),
            replies: HashMap::new(),
            watches: HashMap::new(),
            pending: HashMap::new(),
            notes: Vec::new(),
            mute: false,
            pairing_error: None,
            restart_held: Vec::new(),
        }
    }

    pub fn set_panes(&mut self, panes: Vec<Pane>) {
        self.panes = panes;
    }

    pub fn begin_pairing(&mut self, code: String, now: u64) {
        self.clear_session();
        self.pairing = Some(Pairing {
            code,
            started: now,
            wrong: 0,
        });
        self.paired = None;
        self.pairing_error = None;
    }

    pub fn restore_paired(&mut self, id: String) {
        self.paired = Some(id);
        self.pairing = None;
        self.pairing_error = None;
    }

    pub fn forget(&mut self) {
        self.paired = None;
        self.pairing = None;
        self.pairing_error = None;
        self.clear_session();
        self.mute = false;
    }

    fn clear_session(&mut self) {
        self.held.clear();
        self.watches.clear();
        self.pending.clear();
        self.replies.clear();
        self.restart_held.clear();
    }

    pub fn paired(&self) -> Option<&str> {
        self.paired.as_deref()
    }

    pub fn pairing(&self) -> bool {
        self.pairing.is_some()
    }

    pub fn pairing_error(&self) -> Option<&str> {
        self.pairing_error.as_deref()
    }

    pub fn held_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.held.keys().cloned().collect();
        ids.sort();
        ids
    }

    pub fn restore_held_ids(&mut self, ids: Vec<String>) {
        self.restart_held = ids;
    }

    pub fn remember(&mut self, message_id: String, pane: String) {
        self.replies.insert(message_id, pane);
    }

    pub fn drop_held(&mut self, why: &str) -> Step {
        let mut step = Step::default();
        let held: Vec<String> = self.held.keys().cloned().collect();
        for pane in held {
            let name = self.label(&pane);
            self.held.remove(&pane);
            step.out.push(say(
                format!("Dropped the held message for {name}. {why}"),
                Some(pane),
            ));
        }
        step
    }

    pub fn send_result(&mut self, pane: &str, ok: bool, reason: &str, now: u64) -> Step {
        let mut step = Step::default();
        let text = self.pending.remove(pane).unwrap_or_default();
        if ok {
            self.held.remove(pane);
            let agent = self
                .pane(pane)
                .and_then(|row| row.agent.clone())
                .unwrap_or_else(|| "the agent".into());
            let name = self.label(pane);
            self.watches.insert(
                pane.into(),
                Watch {
                    agent: agent.clone(),
                    at: now,
                },
            );
            step.out.push(say(
                format!("Sent to {agent} in {name}."),
                Some(pane.into()),
            ));
            return step;
        }
        // Only a refusal that can pass keeps a held message.
        if !matches!(reason, "Busy" | "Asking" | "Typing" | "Held") {
            self.held.remove(pane);
        }
        if reason == "NoAgent" {
            let name = self.label(pane);
            step.out.push(say(no_agent(&name), Some(pane.into())));
            return step;
        }
        if matches!(reason, "Busy" | "Asking" | "Typing" | "Held") && !text.is_empty() {
            let first = !self.held.contains_key(pane);
            self.rehold(pane, text, now);
            if first {
                let name = self.label(pane);
                step.out.push(say(
                    format!("Held for {name}: {}.", hold_why(reason)),
                    Some(pane.into()),
                ));
            }
            return step;
        }
        let name = self.label(pane);
        let why = match reason {
            "Off" => "Chat is off for that pane.".to_string(),
            "Text" => TEXT_RULE.to_string(),
            _ => "The message was not sent.".to_string(),
        };
        step.out
            .push(say(format!("{name}: {why}"), Some(pane.into())));
        step
    }

    pub fn message(&mut self, input: In, now: u64) -> Step {
        self.expire_pairing(now);
        match input {
            In::Text {
                from,
                text,
                reply_to,
            } => self.on_text(from, text, reply_to, now),
            In::Tap { from, id, allow } => self.on_tap(from, id, allow),
        }
    }

    pub fn event(&mut self, event: &Value, now: u64) -> Step {
        let _ = now;
        let mut step = Step::default();
        let kind = event["kind"].as_str().unwrap_or("");
        let pane = event["pane"].as_str().unwrap_or("");
        if kind == "reply" {
            self.watches.remove(pane);
        }
        let on = self.pane(pane).is_some_and(|pane| self.here(pane));
        if self.paired.is_none() || self.mute || !on {
            return step;
        }
        let name = self.label(pane);
        let text = event["text"].as_str().unwrap_or("");
        match kind {
            "reply" => {
                let body = clip_reply(text);
                let full = format!("{name} is done. \"{body}\"");
                for chunk in split_say(&full, self.style.say_cap) {
                    step.out.push(say(chunk, Some(pane.into())));
                }
            }
            "question" => {
                let id = event["id"].as_str().unwrap_or("").to_string();
                let tool = one_line(event["tool"].as_str().unwrap_or(""));
                let text = show_hidden(text);
                let shown = if tool.is_empty() {
                    format!("{name} asks to run:\n{text}")
                } else {
                    format!("{name} asks to run {tool}:\n{text}")
                };
                if utf16_len(&shown) > self.style.ask_cap {
                    let full = format!("{shown}\nAnswer it in ptyra.");
                    for chunk in split_say(&full, self.style.say_cap) {
                        step.out.push(say(chunk, Some(pane.into())));
                    }
                } else {
                    step.out.push(Out::Ask {
                        pane: pane.into(),
                        id,
                        text: shown,
                    });
                }
            }
            "alert" => {
                let tool = one_line(event["tool"].as_str().unwrap_or(""));
                let text = show_hidden(text);
                let shown = if tool.is_empty() {
                    format!("{name} needs you:\n{text}\nAnswer it in ptyra.")
                } else {
                    format!("{name} needs you: {tool}\n{text}\nAnswer it in ptyra.")
                };
                for chunk in split_say(&shown, self.style.say_cap) {
                    step.out.push(say(chunk, Some(pane.into())));
                }
            }
            _ => {}
        }
        step
    }

    pub fn tick(&mut self, now: u64) -> Step {
        self.expire_pairing(now);
        let mut step = Step {
            out: std::mem::take(&mut self.notes),
            calls: Vec::new(),
        };
        if !self.restart_held.is_empty() {
            let ids = std::mem::take(&mut self.restart_held);
            for pane in ids {
                let name = self.label(&pane);
                step.out.push(say(
                    format!("ptyra restarted, so the message held for {name} was dropped."),
                    Some(pane),
                ));
            }
        }
        let held: Vec<(String, Held)> = self
            .held
            .iter()
            .map(|(pane, held)| {
                (
                    pane.clone(),
                    Held {
                        text: held.text.clone(),
                        at: held.at,
                        last_try: held.last_try,
                    },
                )
            })
            .collect();
        for (pane, held) in held {
            let name = self.label(&pane);
            if now.saturating_sub(held.at) > HOLD_SECS {
                self.held.remove(&pane);
                step.out.push(say(
                    format!("Dropped the held message for {name} after 12 hours."),
                    Some(pane),
                ));
                continue;
            }
            match self.pane(&pane) {
                None => {
                    self.held.remove(&pane);
                    step.out.push(say(
                        format!("Dropped the held message for {name}. The pane closed."),
                        Some(pane),
                    ));
                }
                Some(row) if !self.here(row) => {
                    self.held.remove(&pane);
                    step.out.push(say(
                        format!("Dropped the held message for {name}. Chat is off."),
                        Some(pane),
                    ));
                }
                Some(row) if row.agent.is_none() => {
                    self.held.remove(&pane);
                    step.out.push(say(
                        format!("Dropped the held message for {name}. The agent left."),
                        Some(pane),
                    ));
                }
                Some(row) if self.ready(row) => {
                    if held.last_try > 0 && now.saturating_sub(held.last_try) < RETRY_SECS {
                        continue;
                    }
                    if let Some(slot) = self.held.get_mut(&pane) {
                        slot.last_try = now;
                    }
                    self.pending.insert(pane.clone(), held.text.clone());
                    step.calls.push(Call::Send {
                        pane,
                        text: held.text,
                    });
                }
                Some(_) => {}
            }
        }
        let watches: Vec<(String, Watch)> = self
            .watches
            .iter()
            .map(|(pane, watch)| {
                (
                    pane.clone(),
                    Watch {
                        agent: watch.agent.clone(),
                        at: watch.at,
                    },
                )
            })
            .collect();
        for (pane, watch) in watches {
            let state = self
                .pane(&pane)
                .and_then(|row| row.state.as_deref())
                .unwrap_or("");
            if state == "working" || state == "blocked" || state == "background" {
                self.watches.remove(&pane);
                continue;
            }
            if now.saturating_sub(watch.at) >= START_SECS {
                self.watches.remove(&pane);
                step.out.push(say(
                    format!(
                        "Typed it, but {} has not started. Check the pane.",
                        watch.agent
                    ),
                    Some(pane),
                ));
            }
        }
        step
    }

    fn on_text(&mut self, from: String, text: String, reply_to: Option<String>, now: u64) -> Step {
        let text = text.trim().to_string();
        if self.paired.as_deref() != Some(from.as_str()) {
            return self.try_pair(from, &text, now);
        }
        match self.command(&text) {
            Some("panes") => Step {
                out: vec![say(self.list_panes(), None)],
                calls: Vec::new(),
            },
            Some("cancel") => self.cancel(),
            Some("mute") => {
                self.mute = true;
                Step {
                    out: vec![say("Muted. Replies stay in the pane.".into(), None)],
                    calls: Vec::new(),
                }
            }
            Some("unmute") => {
                self.mute = false;
                Step {
                    out: vec![say("Unmuted.".into(), None)],
                    calls: Vec::new(),
                }
            }
            Some("start") | Some("help") => Step {
                out: vec![say(self.how_to(), None)],
                calls: Vec::new(),
            },
            Some(_) => Step {
                out: vec![say("That is not a command here.".into(), None)],
                calls: Vec::new(),
            },
            None => self.route(text, reply_to, now),
        }
    }

    fn command<'a>(&self, text: &'a str) -> Option<&'a str> {
        if self.style.prefix.is_empty() {
            return match text {
                "panes" | "cancel" | "mute" | "unmute" | "start" | "help" => Some(text),
                _ => None,
            };
        }
        text.strip_prefix(self.style.prefix)
    }

    fn try_pair(&mut self, from: String, text: &str, now: u64) -> Step {
        let Some(pairing) = self.pairing.as_mut() else {
            return Step::default();
        };
        if now.saturating_sub(pairing.started) > PAIR_SECS {
            self.pairing = None;
            self.pairing_error = Some("The code expired. Connect again for a new one.".into());
            return Step::default();
        }
        if text == "/start" || text.starts_with("/start ") {
            return Step::default();
        }
        if text == pairing.code {
            self.paired = Some(from);
            self.pairing = None;
            self.pairing_error = None;
            return Step {
                out: vec![say(
                    "Paired. Messages from this chat can reach panes you turn on.".into(),
                    None,
                )],
                calls: Vec::new(),
            };
        }
        pairing.wrong += 1;
        if pairing.wrong >= WRONG_CAP {
            self.pairing = None;
            self.pairing_error = Some("Too many wrong codes. Connect again for a new one.".into());
        }
        Step::default()
    }

    fn on_tap(&mut self, from: String, id: String, allow: bool) -> Step {
        if self.paired.as_deref() != Some(from.as_str()) {
            return Step::default();
        }
        Step {
            out: Vec::new(),
            calls: vec![Call::Decide { id, allow }],
        }
    }

    fn route(&mut self, text: String, reply_to: Option<String>, now: u64) -> Step {
        let mut step = Step::default();
        let (pane, body) = if let Some(id) = reply_to.and_then(|id| self.replies.get(&id).cloned())
        {
            (Some(id), text)
        } else if let Some((name, rest)) = text.split_once(':') {
            let name = name.trim();
            let rest = rest.trim().to_string();
            match self.match_pane(name) {
                Match::One(id) => (Some(id), rest),
                Match::Many(ids) => {
                    step.out.push(say(
                        format!(
                            "Several panes are named {name}: {}. Send the id.",
                            ids.join(", ")
                        ),
                        None,
                    ));
                    return step;
                }
                Match::None => {
                    step.out
                        .push(say(format!("No pane called {name} here."), None));
                    return step;
                }
            }
        } else {
            step.out.push(say(
                format!(
                    "Which pane? Name it by title or id, or reply to its message. Send {}panes.",
                    self.style.prefix
                ),
                None,
            ));
            return step;
        };
        let Some(pane) = pane else {
            return step;
        };
        if body.is_empty() {
            step.out
                .push(say("The message is empty.".into(), Some(pane)));
            return step;
        }
        if body.starts_with('/') || body.starts_with('!') || body.chars().count() > TEXT_CAP {
            step.out.push(say(TEXT_RULE.into(), Some(pane.clone())));
            return step;
        }
        let Some(row) = self.pane(&pane).cloned() else {
            step.out
                .push(say("That pane is closed.".into(), Some(pane)));
            return step;
        };
        if row.ssh {
            step.out.push(say(
                format!(
                    "{} is on another host. Chat shows status only.",
                    self.label(&pane)
                ),
                Some(pane),
            ));
            return step;
        }
        if !self.here(&row) {
            step.out.push(say(
                "That pane does not use this chat now.".into(),
                Some(pane),
            ));
            return step;
        }
        if row.agent.is_none() {
            step.out.push(say(no_agent(&self.label(&pane)), Some(pane)));
            return step;
        }
        if self.ready(&row) && !self.held.contains_key(&pane) {
            self.pending.insert(pane.clone(), body.clone());
            step.calls.push(Call::Send {
                pane: pane.clone(),
                text: body,
            });
            return step;
        }
        self.hold(&pane, body, now, &mut step);
        step
    }

    fn hold(&mut self, pane: &str, text: String, now: u64, step: &mut Step) {
        let name = self.label(pane);
        let replaced = self.held.contains_key(pane);
        self.held.insert(
            pane.into(),
            Held {
                text,
                at: now,
                last_try: 0,
            },
        );
        if replaced {
            step.out.push(say(
                format!("Replaced the held message for {name}."),
                Some(pane.into()),
            ));
        } else {
            let why = match self.pane(pane).and_then(|row| row.state.as_deref()) {
                Some("blocked") => "it is asking a question",
                Some("working") | Some("background") => "the agent is working",
                _ => "the agent has not said what it is doing yet",
            };
            step.out
                .push(say(format!("Held for {name}: {why}."), Some(pane.into())));
        }
    }

    fn rehold(&mut self, pane: &str, text: String, now: u64) {
        let at = self.held.get(pane).map(|held| held.at).unwrap_or(now);
        self.held.insert(
            pane.into(),
            Held {
                text,
                at,
                last_try: now,
            },
        );
    }

    fn cancel(&mut self) -> Step {
        if self.held.is_empty() {
            return Step {
                out: vec![say("Nothing is held.".into(), None)],
                calls: Vec::new(),
            };
        }
        self.drop_held("Cancelled.")
    }

    fn expire_pairing(&mut self, now: u64) {
        if let Some(pairing) = &self.pairing {
            if now.saturating_sub(pairing.started) > PAIR_SECS {
                self.pairing = None;
                self.pairing_error = Some("The code expired. Connect again for a new one.".into());
            }
        }
    }

    fn here(&self, pane: &Pane) -> bool {
        pane.chat.as_deref() == Some(self.style.chat.as_str())
    }

    fn ready(&self, pane: &Pane) -> bool {
        self.here(pane)
            && !pane.ssh
            && matches!(pane.state.as_deref(), Some("idle") | Some("done"))
            && pane.agent.is_some()
    }

    fn match_pane(&self, name: &str) -> Match {
        let by_id: Vec<_> = self
            .panes
            .iter()
            .filter(|pane| self.here(pane) && pane.id == name)
            .map(|pane| pane.id.clone())
            .collect();
        if by_id.len() == 1 {
            return Match::One(by_id[0].clone());
        }
        let titled: Vec<_> = self
            .panes
            .iter()
            .filter(|pane| {
                self.here(pane)
                    && pane
                        .title
                        .as_deref()
                        .is_some_and(|title| title.eq_ignore_ascii_case(name))
            })
            .map(|pane| pane.id.clone())
            .collect();
        match titled.len() {
            0 => Match::None,
            1 => Match::One(titled[0].clone()),
            _ => Match::Many(titled),
        }
    }

    fn pane(&self, id: &str) -> Option<&Pane> {
        self.panes.iter().find(|pane| pane.id == id)
    }

    pub fn label(&self, id: &str) -> String {
        // A pane in another chat may have a new name, which belongs to that chat.
        if self
            .pane(id)
            .is_some_and(|row| row.chat.is_some() && !self.here(row))
        {
            return "that pane".into();
        }
        let Some(pane) = self.pane(id) else {
            return id.to_string();
        };
        let title = pane
            .title
            .as_deref()
            .filter(|title| !title.is_empty())
            .unwrap_or(id);
        let shared = self.panes.iter().filter(|other| {
            self.here(other)
                && other
                    .title
                    .as_deref()
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&other.id)
                    == title
        });
        if shared.count() > 1 {
            format!("{title} ({id})")
        } else {
            title.to_string()
        }
    }

    fn list_panes(&self) -> String {
        let on: Vec<&Pane> = self.panes.iter().filter(|pane| self.here(pane)).collect();
        if on.is_empty() {
            return "Chat is off in every pane. Turn it on from a pane's header in ptyra.".into();
        }
        on.iter()
            .map(|pane| {
                let title = pane
                    .title
                    .as_deref()
                    .filter(|title| !title.is_empty())
                    .unwrap_or(&pane.id);
                if pane.agent.is_none() {
                    format!("{title} ({}): no agent yet", pane.id)
                } else {
                    let agent = pane.agent.as_deref().unwrap_or("none");
                    let state = pane.state.as_deref().unwrap_or("unknown");
                    format!("{title} ({}): {agent}, {state}", pane.id)
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn how_to(&self) -> String {
        let p = self.style.prefix;
        format!("Name a pane, then the message: IBAI: next task. Or reply to one of its messages. {p}panes lists panes that are on. {p}cancel drops a held message. {p}mute and {p}unmute control replies.")
    }
}

enum Match {
    One(String),
    Many(Vec<String>),
    None,
}

fn say(text: String, pane: Option<String>) -> Out {
    Out::Say { text, pane }
}

fn clip_reply(text: &str) -> String {
    let count = text.chars().count();
    if count <= REPLY_CAP {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(REPLY_CAP).collect();
    clipped.push_str(" (cut, the rest is in the pane)");
    clipped
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn split_say(text: &str, cap: usize) -> Vec<String> {
    if utf16_len(text) <= cap {
        return vec![text.to_string()];
    }
    let mut parts = Vec::new();
    let mut rest = text;
    while utf16_len(rest) > cap {
        let mut used = 0usize;
        let mut cut = 0usize;
        let mut newline = None;
        for (idx, ch) in rest.char_indices() {
            let next = used + ch.len_utf16();
            if next > cap {
                break;
            }
            used = next;
            cut = idx + ch.len_utf8();
            if ch == '\n' {
                newline = Some(cut);
            }
        }
        let at = newline.filter(|at| *at > 0).unwrap_or(cut);
        if at == 0 {
            break;
        }
        parts.push(rest[..at].trim_end_matches('\n').to_string());
        rest = rest[at..].trim_start_matches('\n');
    }
    if !rest.is_empty() {
        parts.push(rest.to_string());
    }
    parts
}

fn hold_why(reason: &str) -> &'static str {
    match reason {
        "Busy" => "the agent is working",
        "Asking" => "it is asking a question",
        "Typing" => "you are typing there",
        "Held" => "the pane is busy",
        _ => "the pane is busy",
    }
}

fn no_agent(name: &str) -> String {
    format!(
        "No agent has reported in {name} yet. Codex starts reporting after its first message is typed in the pane."
    )
}

/// A tool's name can come from an MCP server, so it must not start a line of its own.
fn one_line(text: &str) -> String {
    show_hidden(text)
        .replace('\n', "\\u{a}")
        .replace('\t', "\\u{9}")
}

fn show_hidden(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if hidden(ch) {
            out.push_str(&format!("\\u{{{:x}}}", ch as u32));
        } else {
            out.push(ch);
        }
    }
    out
}

/// Characters a phone shows as nothing, or that reorder or restart a line.
fn hidden(ch: char) -> bool {
    (ch.is_control() && !matches!(ch, '\n' | '\t'))
        || matches!(
            ch,
            '\u{AD}'
                | '\u{34F}'
                | '\u{61C}'
                | '\u{115F}'..='\u{1160}'
                | '\u{17B4}'..='\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const USER: &str = "42";
    const NOW: u64 = 1_000_000;

    fn style() -> Style {
        Style {
            chat: "telegram".into(),
            prefix: "/",
            say_cap: 4_096,
            ask_cap: 4_096,
        }
    }

    fn pane(id: &str, title: &str, state: &str) -> Pane {
        Pane {
            id: id.into(),
            title: Some(title.into()),
            agent: Some("claude".into()),
            state: Some(state.into()),
            chat: Some("telegram".into()),
            ssh: false,
        }
    }

    fn ready() -> Core {
        let mut core = Core::new(style());
        core.begin_pairing("123456".into(), NOW);
        let paired = core.message(
            In::Text {
                from: USER.into(),
                text: "123456".into(),
                reply_to: None,
            },
            NOW,
        );
        assert_eq!(core.paired(), Some(USER), "{paired:?}");
        core.set_panes(vec![pane("p1", "IBAI", "idle")]);
        core
    }

    fn text(body: &str) -> In {
        In::Text {
            from: USER.into(),
            text: body.into(),
            reply_to: None,
        }
    }

    fn says(step: &Step) -> Vec<&str> {
        step.out
            .iter()
            .filter_map(|out| match out {
                Out::Say { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_message_names_its_pane_by_title() {
        let mut core = ready();
        let step = core.message(text("IBAI: now add tests"), NOW);
        assert_eq!(
            step.calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "now add tests".into()
            }],
            "{step:?}"
        );
        let sent = core.send_result("p1", true, "", NOW);
        assert!(
            says(&sent).iter().any(|line| line.contains("IBAI")),
            "{sent:?}"
        );
    }

    #[test]
    fn a_message_names_its_pane_by_id() {
        let mut core = ready();
        let step = core.message(text("p1: ship it"), NOW);
        assert_eq!(
            step.calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "ship it".into()
            }],
            "{step:?}"
        );
    }

    #[test]
    fn a_reply_goes_to_that_pane() {
        let mut core = ready();
        core.remember("9".into(), "p1".into());
        let step = core.message(
            In::Text {
                from: USER.into(),
                text: "fix the gap too".into(),
                reply_to: Some("9".into()),
            },
            NOW,
        );
        assert_eq!(
            step.calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "fix the gap too".into()
            }],
            "{step:?}"
        );
    }

    #[test]
    fn two_panes_with_one_title_send_nothing() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "idle"), pane("p2", "IBAI", "done")]);
        let step = core.message(text("IBAI: hello"), NOW);
        assert!(step.calls.is_empty(), "{step:?}");
        let said = says(&step).join("\n");
        assert!(said.contains("p1") && said.contains("p2"), "{said}");
    }

    #[test]
    fn a_message_with_no_pane_is_not_sent() {
        let mut core = ready();
        let step = core.message(text("hello there"), NOW);
        assert!(step.calls.is_empty(), "{step:?}");
        assert!(!says(&step).is_empty(), "{step:?}");
    }

    #[test]
    fn panes_lists_each_open_pane() {
        let mut core = ready();
        core.set_panes(vec![
            pane("p1", "IBAI", "done"),
            pane("p2", "wholerun", "idle"),
        ]);
        let step = core.message(text("/panes"), NOW);
        let said = says(&step).join("\n");
        assert!(said.contains("IBAI"), "{said}");
        assert!(said.contains("wholerun"), "{said}");
        assert!(said.contains("done") && said.contains("idle"), "{said}");
        assert!(step.calls.is_empty(), "{step:?}");
    }

    #[test]
    fn cancel_drops_a_held_message() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let held = core.message(text("IBAI: wait for me"), NOW);
        assert!(held.calls.is_empty(), "{held:?}");
        assert!(!says(&held).is_empty(), "{held:?}");
        let step = core.message(text("/cancel"), NOW);
        assert!(!says(&step).is_empty(), "{step:?}");
        core.set_panes(vec![pane("p1", "IBAI", "idle")]);
        let later = core.tick(NOW + 1);
        assert!(later.calls.is_empty(), "{later:?}");
    }

    #[test]
    fn mute_stops_replies_and_unmute_restores_them() {
        let mut core = ready();
        let muted = core.message(text("/mute"), NOW);
        assert!(!says(&muted).is_empty(), "{muted:?}");
        let quiet = core.event(
            &json!({"kind":"reply","id":"e1","pane":"p1","name":"claude","text":"all green"}),
            NOW,
        );
        assert!(quiet.out.is_empty(), "{quiet:?}");
        let unmuted = core.message(text("/unmute"), NOW);
        assert!(!says(&unmuted).is_empty(), "{unmuted:?}");
        let heard = core.event(
            &json!({"kind":"reply","id":"e2","pane":"p1","name":"claude","text":"all green"}),
            NOW,
        );
        assert!(
            says(&heard).iter().any(|line| line.contains("all green")),
            "{heard:?}"
        );
    }

    #[test]
    fn a_pane_that_is_off_or_gone_says_nothing() {
        let mut core = ready();
        core.set_panes(vec![pane_off("p1", "IBAI", "done")]);
        for id in ["p1", "p9"] {
            for kind in ["reply", "question", "alert"] {
                let step = core.event(&json!({"kind":kind,"id":"e1","pane":id,"text":"x"}), NOW);
                assert!(step.out.is_empty(), "{id} {kind} {step:?}");
            }
        }
    }

    #[test]
    fn a_held_message_is_sent_on_idle() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let held = core.message(text("IBAI: later"), NOW);
        assert!(held.calls.is_empty(), "{held:?}");
        core.set_panes(vec![pane("p1", "IBAI", "idle")]);
        let step = core.tick(NOW + 1);
        assert_eq!(
            step.calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "later".into()
            }],
            "{step:?}"
        );
    }

    #[test]
    fn a_held_message_is_sent_on_done() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let held = core.message(text("IBAI: later"), NOW);
        assert!(held.calls.is_empty(), "{held:?}");
        core.set_panes(vec![pane("p1", "IBAI", "done")]);
        let step = core.tick(NOW + 1);
        assert_eq!(
            step.calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "later".into()
            }],
            "{step:?}"
        );
    }

    #[test]
    fn a_newer_held_message_replaces_the_old_one() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let first = core.message(text("IBAI: first"), NOW);
        assert!(first.calls.is_empty(), "{first:?}");
        let second = core.message(text("IBAI: second"), NOW);
        assert!(
            says(&second)
                .iter()
                .any(|line| line.to_lowercase().contains("replace")),
            "{second:?}"
        );
        core.set_panes(vec![pane("p1", "IBAI", "idle")]);
        let step = core.tick(NOW + 1);
        assert_eq!(
            step.calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "second".into()
            }],
            "{step:?}"
        );
    }

    #[test]
    fn a_held_message_with_no_reader_is_dropped_with_one_note() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let _ = core.message(text("IBAI: next"), NOW);
        core.set_panes(vec![pane("p1", "IBAI", "done")]);
        assert_eq!(core.tick(NOW + 1).calls.len(), 1);
        let refused = core.send_result("p1", false, "NoAgent", NOW + 1);
        assert_eq!(says(&refused).len(), 1, "{refused:?}");
        assert!(core.tick(NOW + 5).calls.is_empty(), "still tried");
    }

    #[test]
    fn a_new_message_replaces_a_held_one_and_starts_its_own_clock() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let _ = core.message(text("IBAI: first"), NOW);
        core.set_panes(vec![pane("p1", "IBAI", "idle")]);
        let later = NOW + HOLD_SECS - 1;
        let second = core.message(text("IBAI: second"), later);
        assert!(says(&second)[0].contains("Replaced"), "{second:?}");
        assert_eq!(
            core.tick(NOW + HOLD_SECS + 10).calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "second".into()
            }]
        );
    }

    #[test]
    fn a_held_message_expires_after_twelve_hours() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let held = core.message(text("IBAI: stale"), NOW);
        assert!(held.calls.is_empty(), "{held:?}");
        core.set_panes(vec![pane("p1", "IBAI", "idle")]);
        let step = core.tick(NOW + 12 * 60 * 60 + 1);
        assert!(step.calls.is_empty(), "{step:?}");
        assert!(!says(&step).is_empty(), "{step:?}");
    }

    #[test]
    fn a_held_message_is_dropped_when_the_pane_closes() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let held = core.message(text("IBAI: gone"), NOW);
        assert!(held.calls.is_empty(), "{held:?}");
        core.set_panes(vec![]);
        let step = core.tick(NOW + 1);
        assert!(step.calls.is_empty(), "{step:?}");
        assert!(!says(&step).is_empty(), "{step:?}");
    }

    #[test]
    fn a_stranger_gets_no_output() {
        let mut core = ready();
        let step = core.message(
            In::Text {
                from: "99".into(),
                text: "IBAI: steal this".into(),
                reply_to: None,
            },
            NOW,
        );
        assert!(step.out.is_empty() && step.calls.is_empty(), "{step:?}");
        let tap = core.message(
            In::Tap {
                from: "99".into(),
                id: "q1".into(),
                allow: true,
            },
            NOW,
        );
        assert!(tap.out.is_empty() && tap.calls.is_empty(), "{tap:?}");
    }

    #[test]
    fn a_code_works_once() {
        let mut core = Core::new(style());
        core.begin_pairing("123456".into(), NOW);
        let first = core.message(
            In::Text {
                from: USER.into(),
                text: "123456".into(),
                reply_to: None,
            },
            NOW,
        );
        assert_eq!(core.paired(), Some(USER), "{first:?}");
        assert!(!first.out.is_empty(), "{first:?}");
        let mut other = Core::new(style());
        other.begin_pairing("123456".into(), NOW);
        let used = other.message(
            In::Text {
                from: "7".into(),
                text: "123456".into(),
                reply_to: None,
            },
            NOW,
        );
        // A fresh core with the same code can pair; the original cannot pair a second account.
        let again = core.message(
            In::Text {
                from: "7".into(),
                text: "123456".into(),
                reply_to: None,
            },
            NOW + 1,
        );
        assert_eq!(core.paired(), Some(USER), "{again:?}");
        assert!(again.out.is_empty(), "{again:?}");
        let _ = used;
    }

    #[test]
    fn a_code_does_not_work_after_ten_minutes() {
        let mut live = Core::new(style());
        live.begin_pairing("123456".into(), NOW);
        let ok = live.message(
            In::Text {
                from: USER.into(),
                text: "123456".into(),
                reply_to: None,
            },
            NOW + 9 * 60,
        );
        assert_eq!(live.paired(), Some(USER), "{ok:?}");

        let mut core = Core::new(style());
        core.begin_pairing("123456".into(), NOW);
        let step = core.message(
            In::Text {
                from: USER.into(),
                text: "123456".into(),
                reply_to: None,
            },
            NOW + 10 * 60 + 1,
        );
        assert_eq!(core.paired(), None, "{step:?}");
        assert!(step.out.is_empty(), "{step:?}");
    }

    #[test]
    fn five_wrong_codes_end_pairing() {
        let mut still = Core::new(style());
        still.begin_pairing("123456".into(), NOW);
        for i in 0..4 {
            let step = still.message(
                In::Text {
                    from: USER.into(),
                    text: format!("00000{i}"),
                    reply_to: None,
                },
                NOW,
            );
            assert_eq!(still.paired(), None, "{step:?}");
        }
        let paired = still.message(
            In::Text {
                from: USER.into(),
                text: "123456".into(),
                reply_to: None,
            },
            NOW,
        );
        assert_eq!(still.paired(), Some(USER), "{paired:?}");

        let mut core = Core::new(style());
        core.begin_pairing("123456".into(), NOW);
        for i in 0..5 {
            let step = core.message(
                In::Text {
                    from: USER.into(),
                    text: format!("00000{i}"),
                    reply_to: None,
                },
                NOW,
            );
            assert_eq!(core.paired(), None, "{step:?}");
        }
        assert!(!core.pairing(), "pairing should have ended");
        let step = core.message(
            In::Text {
                from: USER.into(),
                text: "123456".into(),
                reply_to: None,
            },
            NOW,
        );
        assert_eq!(core.paired(), None, "{step:?}");
        assert!(step.out.is_empty(), "{step:?}");
    }

    fn pane_off(id: &str, title: &str, state: &str) -> Pane {
        let mut row = pane(id, title, state);
        row.chat = None;
        row
    }

    fn pane_no_agent(id: &str, title: &str) -> Pane {
        Pane {
            id: id.into(),
            title: Some(title.into()),
            agent: None,
            state: None,
            chat: Some("telegram".into()),
            ssh: false,
        }
    }

    #[test]
    fn start_before_pairing_is_not_a_wrong_code() {
        let mut core = Core::new(style());
        core.begin_pairing("123456".into(), NOW);
        for _ in 0..5 {
            let step = core.message(
                In::Text {
                    from: USER.into(),
                    text: "/start".into(),
                    reply_to: None,
                },
                NOW,
            );
            assert!(step.out.is_empty() && step.calls.is_empty(), "{step:?}");
        }
        assert!(core.pairing(), "five /start messages must not end pairing");
        let paired = core.message(
            In::Text {
                from: USER.into(),
                text: "123456".into(),
                reply_to: None,
            },
            NOW,
        );
        assert_eq!(core.paired(), Some(USER), "{paired:?}");
    }

    #[test]
    fn pairing_end_records_why() {
        let mut expired = Core::new(style());
        expired.begin_pairing("123456".into(), NOW);
        let _ = expired.tick(NOW + 10 * 60 + 1);
        assert!(!expired.pairing());
        assert_eq!(
            expired.pairing_error(),
            Some("The code expired. Connect again for a new one.")
        );

        let mut wrong = Core::new(style());
        wrong.begin_pairing("123456".into(), NOW);
        for i in 0..5 {
            let _ = wrong.message(
                In::Text {
                    from: USER.into(),
                    text: format!("00000{i}"),
                    reply_to: None,
                },
                NOW,
            );
        }
        assert!(!wrong.pairing());
        assert_eq!(
            wrong.pairing_error(),
            Some("Too many wrong codes. Connect again for a new one.")
        );
    }

    #[test]
    fn forget_and_begin_pairing_clear_reply_routes() {
        let mut core = ready();
        core.remember("9".into(), "p1".into());
        core.forget();
        core.restore_paired(USER.into());
        core.set_panes(vec![pane("p1", "IBAI", "idle")]);
        let after_forget = core.message(
            In::Text {
                from: USER.into(),
                text: "fix the gap too".into(),
                reply_to: Some("9".into()),
            },
            NOW,
        );
        assert!(after_forget.calls.is_empty(), "{after_forget:?}");

        let mut again = ready();
        again.remember("9".into(), "p1".into());
        again.begin_pairing("654321".into(), NOW);
        let paired = again.message(
            In::Text {
                from: USER.into(),
                text: "654321".into(),
                reply_to: None,
            },
            NOW,
        );
        assert_eq!(again.paired(), Some(USER), "{paired:?}");
        again.set_panes(vec![pane("p1", "IBAI", "idle")]);
        let after_pair = again.message(
            In::Text {
                from: USER.into(),
                text: "fix the gap too".into(),
                reply_to: Some("9".into()),
            },
            NOW,
        );
        assert!(after_pair.calls.is_empty(), "{after_pair:?}");
    }

    #[test]
    fn sent_is_said_only_after_the_server_accepts() {
        let mut core = ready();
        let step = core.message(text("IBAI: now add tests"), NOW);
        assert_eq!(
            step.calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "now add tests".into()
            }],
            "{step:?}"
        );
        assert!(
            !says(&step).iter().any(|line| line.contains("Sent")),
            "{step:?}"
        );
        let refused = core.send_result("p1", false, "Busy", NOW);
        assert!(
            says(&refused).iter().any(|line| {
                line.to_lowercase().contains("held") && line.contains("the agent is working")
            }),
            "{refused:?}"
        );
        let mut ok = ready();
        let _ = ok.message(text("IBAI: now add tests"), NOW);
        let accepted = ok.send_result("p1", true, "", NOW);
        assert!(
            says(&accepted)
                .iter()
                .any(|line| line.contains("Sent to claude in IBAI")),
            "{accepted:?}"
        );
        for (reason, words) in [
            ("Asking", "it is asking a question"),
            ("Typing", "you are typing there"),
            ("Held", "the pane is busy"),
        ] {
            let mut core = ready();
            let _ = core.message(text("IBAI: later"), NOW);
            let held = core.send_result("p1", false, reason, NOW);
            assert!(
                says(&held).iter().any(|line| line.contains(words)),
                "{reason} {held:?}"
            );
        }
    }

    #[test]
    fn a_held_retry_keeps_the_first_time_and_waits_a_second() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let held = core.message(text("IBAI: later"), NOW);
        assert!(held.calls.is_empty(), "{held:?}");
        core.set_panes(vec![pane("p1", "IBAI", "idle")]);
        let first = core.tick(NOW + 1);
        assert_eq!(first.calls.len(), 1, "{first:?}");
        let refused = core.send_result("p1", false, "Typing", NOW + 1);
        assert!(says(&refused).is_empty(), "{refused:?}");
        let soon = core.tick(NOW + 1);
        assert!(soon.calls.is_empty(), "{soon:?}");
        let later = core.tick(NOW + 2);
        assert_eq!(
            later.calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "later".into()
            }],
            "{later:?}"
        );
        let expired = core.tick(NOW + 12 * 60 * 60 + 1);
        assert!(expired.calls.is_empty(), "{expired:?}");
        assert!(!says(&expired).is_empty(), "{expired:?}");
    }

    #[test]
    fn a_pane_with_no_agent_is_refused_at_once() {
        let mut core = ready();
        core.set_panes(vec![pane_no_agent("p1", "IBAI")]);
        let step = core.message(text("IBAI: hello"), NOW);
        assert!(step.calls.is_empty(), "{step:?}");
        assert!(
            says(&step).iter().any(|line| {
                line.contains("Codex starts reporting after its first message is typed in the pane")
            }),
            "{step:?}"
        );
        assert!(core.held_ids().is_empty());
        let later = core.tick(NOW + 1);
        assert!(later.calls.is_empty() && later.out.is_empty(), "{later:?}");
    }

    #[test]
    fn turning_chat_off_drops_the_held_message() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let held = core.message(text("IBAI: wait"), NOW);
        assert!(held.calls.is_empty(), "{held:?}");
        assert!(!core.held_ids().is_empty());
        core.set_panes(vec![pane_off("p1", "IBAI", "idle")]);
        let step = core.tick(NOW + 1);
        assert!(step.calls.is_empty(), "{step:?}");
        assert!(!says(&step).is_empty(), "{step:?}");
        assert!(core.held_ids().is_empty());
        core.set_panes(vec![pane("p1", "IBAI", "idle")]);
        let again = core.tick(NOW + 2);
        assert!(again.calls.is_empty(), "{again:?}");
    }

    #[test]
    fn a_restart_names_the_pane_whose_held_message_was_dropped() {
        let mut core = ready();
        core.restore_held_ids(vec!["p1".into()]);
        let step = core.tick(NOW);
        let said = says(&step).join("\n");
        assert!(
            said.contains("ptyra restarted, so the message held for IBAI was dropped."),
            "{said}"
        );
        assert!(core.held_ids().is_empty());
    }

    #[test]
    fn a_muted_reply_still_clears_the_start_watch() {
        let mut core = ready();
        let _ = core.message(text("IBAI: go"), NOW);
        let sent = core.send_result("p1", true, "", NOW);
        assert!(!says(&sent).is_empty(), "{sent:?}");
        let muted = core.message(text("/mute"), NOW);
        assert!(!says(&muted).is_empty(), "{muted:?}");
        let quiet = core.event(
            &json!({"kind":"reply","id":"e1","pane":"p1","name":"claude","text":"all green"}),
            NOW,
        );
        assert!(quiet.out.is_empty(), "{quiet:?}");
        let later = core.tick(NOW + 11);
        assert!(
            !says(&later)
                .iter()
                .any(|line| line.contains("has not started")),
            "{later:?}"
        );
    }

    #[test]
    fn a_tap_is_always_left_to_the_server() {
        let mut core = ready();
        let tap = core.message(
            In::Tap {
                from: USER.into(),
                id: "q1".into(),
                allow: true,
            },
            NOW,
        );
        assert_eq!(
            tap.calls,
            vec![Call::Decide {
                id: "q1".into(),
                allow: true
            }],
            "{tap:?}"
        );
        assert!(tap.out.is_empty(), "{tap:?}");
    }

    #[test]
    fn a_long_question_is_split_without_buttons() {
        let mut core = ready();
        let body = "x".repeat(5_000);
        let step = core.event(
            &json!({"kind":"question","id":"q9","pane":"p1","name":"claude","tool":"Bash","text": body}),
            NOW,
        );
        assert!(
            !step.out.iter().any(|out| matches!(out, Out::Ask { .. })),
            "{step:?}"
        );
        let said = says(&step);
        assert!(said.len() > 1, "{step:?}");
        assert!(
            said.last()
                .is_some_and(|line| line.contains("Answer it in ptyra.")),
            "{step:?}"
        );
        for line in &said {
            assert!(utf16_len(line) <= 4_096, "{}", utf16_len(line));
        }
    }

    #[test]
    fn split_counts_utf16_and_prefers_a_newline() {
        let mut core = ready();
        let mut body = "a".repeat(4_000);
        body.push('\n');
        body.push_str(&"b".repeat(200));
        let step = core.event(
            &json!({"kind":"reply","id":"e1","pane":"p1","name":"claude","text": body}),
            NOW,
        );
        let said = says(&step);
        assert!(said.len() >= 2, "{step:?}");
        assert!(said[0].contains('\n') || said[0].ends_with('a'), "{said:?}");
        assert!(said.iter().all(|line| utf16_len(line) <= 4_096), "{said:?}");

        let emoji = "😀".repeat(3_000);
        let wide = core.event(
            &json!({"kind":"reply","id":"e2","pane":"p1","name":"claude","text": emoji}),
            NOW,
        );
        let parts = says(&wide);
        assert!(parts.len() > 1, "{wide:?}");
        for line in &parts {
            assert!(utf16_len(line) <= 4_096, "{}", utf16_len(line));
            assert!(!line.contains('\u{FFFD}'), "{line}");
        }
    }

    #[test]
    fn a_cut_reply_says_the_rest_is_in_the_pane() {
        let mut core = ready();
        let body = "z".repeat(12_001);
        let step = core.event(
            &json!({"kind":"reply","id":"e1","pane":"p1","name":"claude","text": body}),
            NOW,
        );
        let said = says(&step).join("");
        assert!(said.contains("(cut, the rest is in the pane)"), "{said}");
    }

    #[test]
    fn an_alert_asks_the_user_in_ptyra() {
        let mut core = ready();
        let step = core.event(
            &json!({"kind":"alert","id":"e1","pane":"p1","name":"codex","tool":"Bash","text":"git push"}),
            NOW,
        );
        let said = says(&step).join("\n");
        assert!(
            said.contains("IBAI needs you: Bash\ngit push\nAnswer it in ptyra."),
            "{said}"
        );
    }

    #[test]
    fn panes_lists_only_panes_that_are_on() {
        let mut core = ready();
        core.set_panes(vec![
            pane("p1", "IBAI", "done"),
            pane_off("p2", "wholerun", "idle"),
        ]);
        let step = core.message(text("/panes"), NOW);
        let said = says(&step).join("\n");
        assert!(said.contains("IBAI (p1): claude, done"), "{said}");
        assert!(!said.contains("wholerun"), "{said}");
        assert!(!said.contains(" / "), "{said}");

        core.set_panes(vec![pane_off("p1", "IBAI", "done")]);
        let none = core.message(text("/panes"), NOW);
        let empty = says(&none).join("\n");
        assert!(
            empty.contains("Chat is off in every pane. Turn it on from a pane's header in ptyra."),
            "{empty}"
        );
    }

    #[test]
    fn duplicate_titles_are_named_with_their_ids() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "idle"), pane("p2", "IBAI", "done")]);
        let step = core.message(text("p1: hello"), NOW);
        let _ = core.send_result("p1", true, "", NOW);
        let listed = core.message(text("/panes"), NOW);
        let said = says(&listed).join("\n");
        assert!(said.contains("IBAI (p1)"), "{said}");
        assert!(said.contains("IBAI (p2)"), "{said}");
        let reply = core.event(
            &json!({"kind":"reply","id":"e1","pane":"p1","name":"claude","text":"ok"}),
            NOW,
        );
        assert!(
            says(&reply).iter().any(|line| line.contains("IBAI (p1)")),
            "{reply:?}"
        );
        let _ = step;
    }

    #[test]
    fn start_and_help_explain_and_unknown_slash_is_refused() {
        let mut core = ready();
        for cmd in ["/start", "/help"] {
            let step = core.message(text(cmd), NOW);
            let said = says(&step).join("\n");
            assert!(said.contains("/panes"), "{cmd} {said}");
            assert!(step.calls.is_empty(), "{step:?}");
        }
        let unknown = core.message(text("/nope"), NOW);
        let said = says(&unknown).join("\n");
        assert!(said.to_lowercase().contains("not a command"), "{said}");
        assert!(unknown.calls.is_empty(), "{unknown:?}");
    }

    #[test]
    fn pane_text_that_starts_with_slash_or_bang_is_refused() {
        let mut core = ready();
        let slash = core.message(text("IBAI: /quit"), NOW);
        assert!(slash.calls.is_empty(), "{slash:?}");
        assert!(
            says(&slash).iter().any(|line| {
                line.contains(
                    "Messages cannot start with / or !, and can be up to 8,000 characters.",
                )
            }),
            "{slash:?}"
        );
        let bang = core.message(text("IBAI: !ls"), NOW);
        assert!(bang.calls.is_empty(), "{bang:?}");
        let long = format!("IBAI: {}", "a".repeat(8_001));
        let over = core.message(text(&long), NOW);
        assert!(over.calls.is_empty(), "{over:?}");
        let refused = {
            let mut core = ready();
            let _ = core.message(text("IBAI: hello"), NOW);
            core.send_result("p1", false, "Text", NOW)
        };
        assert!(
            says(&refused).iter().any(|line| {
                line.contains(
                    "Messages cannot start with / or !, and can be up to 8,000 characters.",
                )
            }),
            "{refused:?}"
        );
    }

    fn slack() -> Style {
        Style {
            chat: "slack/T1".into(),
            prefix: "",
            say_cap: 3_000,
            ask_cap: 3_000,
        }
    }

    fn pane_in(id: &str, title: &str, state: &str, chat: &str) -> Pane {
        let mut row = pane(id, title, state);
        row.chat = Some(chat.into());
        row
    }

    fn ready_style(style: Style) -> Core {
        let mut core = Core::new(style);
        core.begin_pairing("123456".into(), NOW);
        let paired = core.message(
            In::Text {
                from: USER.into(),
                text: "123456".into(),
                reply_to: None,
            },
            NOW,
        );
        assert_eq!(core.paired(), Some(USER), "{paired:?}");
        core
    }

    fn says_join(step: &Step) -> String {
        says(step).join("\n")
    }

    #[test]
    fn only_this_chats_panes_are_listed() {
        let mut core = ready();
        core.set_panes(vec![
            pane("p1", "IBAI", "done"),
            pane_in("p2", "gateway", "idle", "slack/T1"),
            Pane {
                id: "p3".into(),
                title: Some("offpane".into()),
                agent: Some("claude".into()),
                state: Some("idle".into()),
                chat: None,
                ssh: false,
            },
        ]);
        let step = core.message(text("/panes"), NOW);
        let said = says_join(&step);
        assert!(said.contains("IBAI"), "{said}");
        assert!(!said.contains("gateway"), "{said}");
        assert!(!said.contains("offpane"), "{said}");
        assert!(step.calls.is_empty(), "{step:?}");
    }

    #[test]
    fn a_pane_in_another_chat_is_no_pane_here() {
        let mut core = ready();
        core.set_panes(vec![
            pane("p1", "IBAI", "idle"),
            pane_in("p2", "gateway", "idle", "slack/T1"),
        ]);
        let other = core.message(text("gateway: hello"), NOW);
        assert!(other.calls.is_empty(), "{other:?}");
        assert_eq!(
            says_join(&other),
            "No pane called gateway here.",
            "{other:?}"
        );

        let missing = core.message(text("nosuch: hello"), NOW);
        assert!(missing.calls.is_empty(), "{missing:?}");
        assert_eq!(
            says_join(&missing),
            "No pane called nosuch here.",
            "{missing:?}"
        );
    }

    #[test]
    fn a_dropped_message_does_not_name_a_pane_that_left() {
        for restarted in [false, true] {
            let mut core = ready();
            if restarted {
                core.restore_held_ids(vec!["p1".into()]);
            } else {
                core.set_panes(vec![pane("p1", "IBAI", "working")]);
                core.message(text("IBAI: wait"), NOW);
            }
            core.set_panes(vec![pane_in("p1", "secret-plan", "idle", "slack/T1")]);
            let said = says_join(&core.tick(NOW + 1));
            assert!(!said.is_empty(), "restarted {restarted}");
            assert!(!said.contains("secret-plan"), "{said}");
        }
        let mut core = ready();
        core.set_panes(vec![pane_in("p1", "secret-plan", "idle", "slack/T1")]);
        for reason in ["Off", "NoAgent", "Busy", "Rejected"] {
            let said = says_join(&core.send_result("p1", false, reason, NOW));
            assert!(!said.contains("secret-plan"), "{reason} {said}");
        }
    }

    /// The pane may have a new name by now, which belongs to its new chat.
    #[test]
    fn a_reply_to_a_pane_that_left_does_not_name_it() {
        let mut core = ready();
        core.remember("9".into(), "p1".into());
        core.set_panes(vec![pane_in("p1", "secret-plan", "idle", "slack/T1")]);
        let step = core.message(
            In::Text {
                from: USER.into(),
                text: "hello".into(),
                reply_to: Some("9".into()),
            },
            NOW,
        );
        assert!(step.calls.is_empty(), "{step:?}");
        assert_eq!(says_join(&step), "That pane does not use this chat now.");
    }

    #[test]
    fn line_tricks_in_a_question_are_shown() {
        let shown = show_hidden("ls\r\u{2028}\u{ad}\u{e0041}\u{1b}\nrm\t\u{e9}");
        assert_eq!(
            shown,
            "ls\\u{d}\\u{2028}\\u{ad}\\u{e0041}\\u{1b}\nrm\t\u{e9}"
        );
    }

    #[test]
    fn one_title_in_two_chats_is_not_ambiguous() {
        let mut core = ready();
        core.set_panes(vec![
            pane("p1", "gateway", "idle"),
            pane_in("p2", "gateway", "idle", "slack/T1"),
        ]);
        let step = core.message(text("gateway: hello"), NOW);
        assert_eq!(
            step.calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "hello".into()
            }],
            "{step:?}"
        );
        let said = says_join(&step);
        assert!(!said.to_lowercase().contains("several"), "{said}");
        assert!(!said.contains("p2"), "{said}");
    }

    #[test]
    fn bare_words_are_commands_without_a_prefix() {
        let mut core = ready_style(slack());
        core.set_panes(vec![pane_in("p1", "panes", "done", "slack/T1")]);
        let listed = core.message(text("panes"), NOW);
        let said = says_join(&listed);
        assert!(said.contains("panes (p1)"), "{said}");
        assert!(listed.calls.is_empty(), "{listed:?}");

        let named = core.message(text("panes: hi"), NOW);
        assert_eq!(
            named.calls,
            vec![Call::Send {
                pane: "p1".into(),
                text: "hi".into()
            }],
            "{named:?}"
        );

        core.set_panes(vec![pane_in("p1", "panes", "working", "slack/T1")]);
        let held = core.message(text("panes: wait"), NOW);
        assert!(held.calls.is_empty(), "{held:?}");
        let cancelled = core.message(text("cancel"), NOW);
        assert!(!says(&cancelled).is_empty(), "{cancelled:?}");
        core.set_panes(vec![pane_in("p1", "panes", "idle", "slack/T1")]);
        let later = core.tick(NOW + 1);
        assert!(later.calls.is_empty(), "{later:?}");

        let muted = core.message(text("mute"), NOW);
        assert!(!says(&muted).is_empty(), "{muted:?}");
        let quiet = core.event(
            &json!({"kind":"reply","id":"e1","pane":"p1","name":"claude","text":"all green"}),
            NOW,
        );
        assert!(quiet.out.is_empty(), "{quiet:?}");
        let unmuted = core.message(text("unmute"), NOW);
        assert!(!says(&unmuted).is_empty(), "{unmuted:?}");
    }

    #[test]
    fn hidden_characters_in_a_question_are_shown() {
        let mut core = ready();
        let hidden = "git push \u{202A}\u{202B}\u{202C}\u{202D}\u{202E}\u{2066}\u{2067}\u{2068}\u{2069}\u{200B}\u{200C}\u{200D}\u{200E}\u{200F}\u{FEFF}origin";
        let step = core.event(
            &json!({"kind":"question","id":"q1","pane":"p1","name":"claude","tool":"Bash","text": hidden}),
            NOW,
        );
        let shown = step
            .out
            .iter()
            .find_map(|out| match out {
                Out::Ask { text, .. } => Some(text.as_str()),
                Out::Say { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or("");
        for (ch, written) in [
            ('\u{202A}', "\\u{202a}"),
            ('\u{202B}', "\\u{202b}"),
            ('\u{202C}', "\\u{202c}"),
            ('\u{202D}', "\\u{202d}"),
            ('\u{202E}', "\\u{202e}"),
            ('\u{2066}', "\\u{2066}"),
            ('\u{2067}', "\\u{2067}"),
            ('\u{2068}', "\\u{2068}"),
            ('\u{2069}', "\\u{2069}"),
            ('\u{200B}', "\\u{200b}"),
            ('\u{200C}', "\\u{200c}"),
            ('\u{200D}', "\\u{200d}"),
            ('\u{200E}', "\\u{200e}"),
            ('\u{200F}', "\\u{200f}"),
            ('\u{FEFF}', "\\u{feff}"),
        ] {
            assert!(
                !shown.contains(ch),
                "{shown:?} still has U+{:04X}",
                ch as u32
            );
            assert!(shown.contains(written), "{shown:?} missing {written}");
        }
        assert!(shown.contains("git push"), "{shown:?}");
        assert!(shown.contains("origin"), "{shown:?}");
    }

    #[test]
    fn a_tool_name_cannot_disguise_the_question() {
        for kind in ["question", "alert"] {
            let mut core = ready();
            let step = core.event(
                &json!({"kind": kind, "id": "q1", "pane": "p1", "name": "claude",
                    "tool": "Read:\nls\n\t\u{202E}x", "text": "rm\u{200B} -rf ~"}),
                NOW,
            );
            let shown = match &step.out[0] {
                Out::Ask { text, .. } | Out::Say { text, .. } => text.clone(),
                other => panic!("{other:?}"),
            };
            let mut lines = shown.lines();
            let first = lines.next().unwrap();
            assert!(
                first.contains("Read:\\u{a}ls\\u{a}\\u{9}\\u{202e}x"),
                "{shown:?}"
            );
            assert_eq!(lines.next(), Some("rm\\u{200b} -rf ~"), "{shown:?}");
        }
    }

    #[test]
    fn a_pane_that_changed_chat_drops_its_held_message() {
        let mut core = ready();
        core.set_panes(vec![pane("p1", "IBAI", "working")]);
        let held = core.message(text("IBAI: wait"), NOW);
        assert!(held.calls.is_empty(), "{held:?}");
        assert!(!core.held_ids().is_empty(), "message was not held");
        core.set_panes(vec![pane_in("p1", "IBAI", "idle", "slack/T1")]);
        let step = core.tick(NOW + 1);
        assert!(step.calls.is_empty(), "{step:?}");
        assert!(core.held_ids().is_empty(), "{step:?}");
        assert!(!says(&step).is_empty(), "{step:?}");
    }

    #[test]
    fn panes_says_no_agent_yet() {
        let mut core = ready();
        core.set_panes(vec![Pane {
            id: "p1".into(),
            title: Some("IBAI".into()),
            agent: None,
            state: None,
            chat: Some("telegram".into()),
            ssh: false,
        }]);
        let step = core.message(text("/panes"), NOW);
        let said = says_join(&step);
        assert!(said.contains("no agent yet"), "{said}");
        assert!(!said.contains("none, unknown"), "{said}");
    }

    #[test]
    fn a_pane_with_no_agent_says_codex_starts_reporting() {
        let mut core = ready();
        core.set_panes(vec![Pane {
            id: "p1".into(),
            title: Some("IBAI".into()),
            agent: None,
            state: None,
            chat: Some("telegram".into()),
            ssh: false,
        }]);
        let step = core.message(text("IBAI: hello"), NOW);
        assert!(step.calls.is_empty(), "{step:?}");
        let said = says_join(&step);
        assert!(
            said.contains("Codex starts reporting after its first message is typed in the pane"),
            "{said}"
        );
    }

    fn utf16_len(text: &str) -> usize {
        text.encode_utf16().count()
    }
}
