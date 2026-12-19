//! Grid socket session. One dirty frame per client. Scrollback is pull.

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::mpsc::SyncSender;
use std::{fs, io};

use serde::Serialize;
use serde_json::{json, Value};

use crate::Screen;

const PROTO: u32 = 1;
const DIFF_CAP: usize = 1024;
const LAG: u64 = 30;
const ACK_WAIT_MS: u64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidthMode {
    Emulator,
    Wcwidth,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    Busy,
    NoIntegration,
    Rejected,
    UnknownPane,
    ProtocolMismatch,
}

#[derive(Debug, Serialize)]
pub struct Welcome {
    pub proto: u32,
    pub server_version: String,
    pub connection_id: String,
    pub caps_accepted: Vec<String>,
}

#[derive(Debug)]
pub struct HeldEvent {
    pub grid_seq: u64,
}

#[derive(Debug)]
pub struct Flushed {
    pub kind: String,
    pub text: String,
    pub seq: u64,
}

#[derive(Debug)]
pub struct Publish {
    pub delivered: bool,
    pub needs_snapshot: bool,
}

struct HelloMsg {
    binding: Option<(String, String)>,
    proto: u32,
    token: Option<String>,
    principal: Option<String>,
    caps: Vec<String>,
}

struct Dirty {
    paints: u64,
    seq: u64,
    text: String,
}

struct Event {
    grid_seq: u64,
    applied: bool,
}

struct Client {
    view: Option<String>,
    pane: String,
    id: String,
    peer: Option<u32>,
    caps: Vec<String>,
    acked: u64,
    dirty: Option<Dirty>,
    in_flight: Option<u64>,
    last_flush: Option<u64>,
    force_snapshot: bool,
    events: Vec<Event>,
}

pub struct Grid {
    pane: String,
    next_conn: u64,
    clients: Vec<Client>,
    closed: u64,
    restarted: bool,
    busy: bool,
    integration: bool,
    account: Option<String>,
    raw: HashMap<String, Vec<u8>>,
    palette: [Option<[u8; 3]>; 256],
}

impl Grid {
    pub fn open(pane: &str) -> Self {
        Self {
            pane: pane.to_string(),
            next_conn: 1,
            clients: Vec::new(),
            closed: 0,
            restarted: false,
            busy: false,
            integration: true,
            account: None,
            raw: HashMap::new(),
            palette: [None; 256],
        }
    }

    pub fn follow_views(&mut self, bus: &crate::Bus) -> Vec<String> {
        bus.primary().clone_into(&mut self.pane);
        let mut changed = Vec::new();
        for client in &mut self.clients {
            let pane = client
                .view
                .as_deref()
                .and_then(|v| bus.grid_pane(v, None))
                .unwrap_or(bus.primary());
            if client.pane != pane {
                pane.clone_into(&mut client.pane);
                client.force_snapshot = true;
                client.in_flight = None;
                client.dirty = None;
                changed.push(client.id.clone());
            }
        }
        changed
    }

    pub fn disconnect(&mut self, id: &str) {
        self.clients.retain(|c| c.id != id);
    }

    pub fn pane_for(&self, id: &str) -> Option<&str> {
        self.clients
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.pane.as_str())
    }

    pub fn ids_for(&self, pane: &str) -> Vec<String> {
        self.clients
            .iter()
            .filter(|c| c.pane == pane)
            .map(|c| c.id.clone())
            .collect()
    }

    pub fn restarted(&self) -> bool {
        self.restarted
    }

    pub fn closed_connections(&self) -> u64 {
        self.closed
    }

    pub fn connection_open(&self, id: &str) -> bool {
        self.clients.iter().any(|client| client.id == id)
    }

    pub fn ids(&self) -> Vec<String> {
        self.clients
            .iter()
            .map(|client| client.id.clone())
            .collect()
    }

    pub fn peer_uid(&self, id: &str) -> Option<u32> {
        self.clients
            .iter()
            .find(|client| client.id == id)
            .and_then(|client| client.peer)
    }

    pub fn set_account(&mut self, account: &str) {
        self.account = Some(account.to_string());
    }

    pub fn hello(&mut self, request: &str, peer: Option<u32>) -> Result<Welcome, Fault> {
        self.hello_with_bus(request, peer, None)
    }

    pub fn hello_with_bus(
        &mut self,
        request: &str,
        peer: Option<u32>,
        bus: Option<&crate::Bus>,
    ) -> Result<Welcome, Fault> {
        let msg: HelloMsg = parse_hello(request).map_err(|_| Fault::Rejected)?;
        if msg.proto != PROTO {
            self.closed += 1;
            return Err(Fault::ProtocolMismatch);
        }
        let token = msg.token.unwrap_or_default();
        if peer.is_none() && token.is_empty() {
            return Err(Fault::Rejected);
        }
        if let Some(account) = &self.account {
            if msg.principal.as_deref() != Some(account.as_str()) {
                return Err(Fault::Rejected);
            }
        }
        let (view, pane) = match msg.binding {
            Some((view, token)) => {
                let pane = bus
                    .and_then(|b| b.grid_pane(&view, Some(&token)))
                    .ok_or(Fault::Rejected)?;
                (Some(view), pane.to_owned())
            }
            None => (None, self.pane.clone()),
        };
        let id = format!("c{}", self.next_conn);
        self.next_conn += 1;
        let caps = msg
            .caps
            .into_iter()
            .filter(|cap| cap == "images" || cap == "kitty")
            .collect();
        self.clients.push(Client {
            view,
            pane,
            id: id.clone(),
            peer,
            caps,
            acked: 0,
            dirty: None,
            in_flight: None,
            last_flush: None,
            force_snapshot: false,
            events: Vec::new(),
        });
        let caps_accepted = self
            .clients
            .last()
            .map(|client| client.caps.clone())
            .unwrap_or_default();
        Ok(Welcome {
            proto: PROTO,
            server_version: "0.1.0".to_string(),
            connection_id: id,
            caps_accepted,
        })
    }

    pub fn same_cell_model(&self, left: &str, right: &str) -> bool {
        self.connection_open(left)
            && self.connection_open(right)
            && self.truecolor(left)
            && self.truecolor(right)
            && self.underline_styles(left)
            && self.hyperlinks(left)
    }

    pub fn truecolor(&self, id: &str) -> bool {
        self.connection_open(id)
    }

    pub fn underline_styles(&self, id: &str) -> bool {
        self.connection_open(id)
    }

    pub fn hyperlinks(&self, id: &str) -> bool {
        self.connection_open(id)
    }

    pub fn accepts_image(&self, id: &str) -> bool {
        self.clients
            .iter()
            .any(|client| client.id == id && client.caps.iter().any(|cap| cap == "images"))
    }

    pub fn kitty(&self, id: &str) -> bool {
        self.clients
            .iter()
            .any(|client| client.id == id && client.caps.iter().any(|cap| cap == "kitty"))
    }

    pub fn hold_lease(&mut self) {
        self.busy = true;
    }

    pub fn release_lease(&mut self) {
        self.busy = false;
    }

    pub fn set_integration(&mut self, on: bool) {
        self.integration = on;
    }

    pub fn mutate(&mut self, _id: &str, request: &str) -> Result<(), Fault> {
        let value: Value = serde_json::from_str(request).map_err(|_| Fault::Rejected)?;
        let req = value
            .get("req_id")
            .and_then(|req| req.as_str())
            .unwrap_or("");
        if req.is_empty() {
            return Err(Fault::Rejected);
        }
        let pane = value
            .get("pane")
            .and_then(|pane| pane.as_str())
            .unwrap_or("");
        if pane != self.pane {
            return Err(Fault::UnknownPane);
        }
        if self.busy {
            return Err(Fault::Busy);
        }
        if !self.integration {
            return Err(Fault::NoIntegration);
        }
        Ok(())
    }

    pub fn emit_block(&mut self, id: &str, _block: &str, seq: u64, _kind: &str) {
        self.push_event(id, seq);
    }

    pub fn emit_agent(&mut self, id: &str, _name: &str, seq: u64, _state: &str) {
        self.push_event(id, seq);
    }

    pub fn emit_ask(&mut self, id: &str, seq: u64, _prompt: &str) {
        self.push_event(id, seq);
    }

    pub fn emit_notify(&mut self, id: &str, seq: u64, _text: &str) {
        self.push_event(id, seq);
    }

    pub fn held(&self, id: &str) -> Vec<HeldEvent> {
        self.events(id, false)
    }

    pub fn ready(&self, id: &str) -> Vec<HeldEvent> {
        self.events(id, true)
    }

    pub fn apply(&mut self, id: &str, seq: u64) {
        if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
            for event in &mut client.events {
                if event.grid_seq <= seq {
                    event.applied = true;
                }
            }
        }
    }

    pub fn paint(&mut self, id: &str, seq: u64, _col: u16, text: &str) {
        if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
            // Global sequence gaps include other panes. Only count paints for this client.
            let paints = client
                .dirty
                .as_ref()
                .map_or(1, |d| d.paints.saturating_add(1));
            client.dirty = Some(Dirty {
                paints,
                seq,
                text: text.to_string(),
            });
        }
    }

    /// The client has a frame painted and not yet flushed.
    pub fn waiting(&self, id: &str) -> bool {
        self.clients
            .iter()
            .any(|client| client.id == id && client.dirty.is_some())
    }

    pub fn flush(&mut self, id: &str, now_ms: u64) -> Option<Flushed> {
        let client = self.clients.iter_mut().find(|client| client.id == id)?;
        if client.in_flight.is_some() {
            // An unacked frame older than ACK_WAIT_MS is lag: drop it and send a snapshot,
            // so a client that missed an ack is not stuck until LAG more frames arrive.
            let stale = client
                .last_flush
                .is_some_and(|sent| now_ms >= sent.saturating_add(ACK_WAIT_MS));
            if !stale {
                return None;
            }
            client.in_flight = None;
            client.force_snapshot = true;
        }
        if let Some(last) = client.last_flush {
            // A single paint is a keystroke echo: send it now. Coalesced paints
            // are a flood and stay on the 16 ms pace.
            let flood = client.dirty.as_ref().is_some_and(|dirty| dirty.paints > 1);
            if flood && now_ms < last.saturating_add(16) {
                return None;
            }
        }
        let dirty = client.dirty.take()?;
        let lag = dirty.paints > LAG || (client.acked == 0 && dirty.seq > LAG);
        let oversized = dirty.text.len() > DIFF_CAP;
        let kind = if client.force_snapshot || lag || oversized {
            "snapshot"
        } else {
            "diff"
        };
        client.force_snapshot = false;
        client.in_flight = Some(dirty.seq);
        client.last_flush = Some(now_ms);
        Some(Flushed {
            kind: kind.to_string(),
            text: dirty.text,
            seq: dirty.seq,
        })
    }

    pub fn ack(&mut self, id: &str, seq: u64) {
        if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
            if client.in_flight.is_some_and(|sent| seq >= sent) {
                client.in_flight = None;
                client.acked = seq;
            }
        }
    }

    pub fn reconnect(&mut self, id: &str) {
        if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
            client.force_snapshot = true;
            client.in_flight = None;
        }
    }

    pub fn try_publish(tx: &SyncSender<Vec<u8>>, bytes: Vec<u8>) -> Publish {
        match tx.try_send(bytes) {
            Ok(()) => Publish {
                delivered: true,
                needs_snapshot: false,
            },
            Err(_) => Publish {
                delivered: false,
                needs_snapshot: true,
            },
        }
    }

    pub fn write_output(&mut self, bytes: &[u8]) {
        self.raw
            .entry(self.pane.clone())
            .or_default()
            .extend_from_slice(bytes);
    }

    pub fn scrollback(&self, raw_off: u64, max_bytes: u64) -> Vec<u8> {
        self.pane_scrollback(&self.pane, raw_off, max_bytes)
    }

    pub fn forget_output(&mut self, pane: &str) {
        self.raw.remove(pane);
    }

    pub fn append_output(&mut self, pane: &str, bytes: &[u8]) {
        self.raw
            .entry(pane.to_owned())
            .or_default()
            .extend_from_slice(bytes);
    }

    pub fn pane_scrollback(&self, pane: &str, raw_off: u64, max_bytes: u64) -> Vec<u8> {
        let Some(raw) = self.raw.get(pane) else {
            return vec![];
        };
        let start = usize::try_from(raw_off).unwrap_or(0).min(raw.len());
        let end = start.saturating_add(usize::try_from(max_bytes).unwrap_or(0));
        let end = end.min(raw.len());
        raw[start..end].to_vec()
    }

    pub fn pushed_history(&self, _id: &str) -> u64 {
        0
    }

    pub fn predict(&self, _text: &str) -> Option<String> {
        None
    }

    pub fn palette(&self, index: u8) -> Option<[u8; 3]> {
        self.palette[usize::from(index)]
    }

    pub fn set_palette_from_client(&mut self, _index: u8, _rgb: [u8; 3]) -> Result<(), Fault> {
        Err(Fault::Rejected)
    }

    pub fn note_palette(&mut self, index: u8, rgb: [u8; 3]) {
        self.palette[usize::from(index)] = Some(rgb);
    }

    fn push_event(&mut self, id: &str, seq: u64) {
        if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
            client.events.push(Event {
                grid_seq: seq,
                applied: false,
            });
        }
    }

    fn events(&self, id: &str, applied: bool) -> Vec<HeldEvent> {
        self.clients
            .iter()
            .find(|client| client.id == id)
            .map(|client| {
                client
                    .events
                    .iter()
                    .filter(|event| event.applied == applied)
                    .map(|event| HeldEvent {
                        grid_seq: event.grid_seq,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

pub fn glyph_width(text: &str, mode: WidthMode) -> u8 {
    match mode {
        WidthMode::Wcwidth if text.chars().any(|ch| (ch as u32) >= 0x1F000) => 1,
        WidthMode::Wcwidth | WidthMode::Emulator => emulator_width(text),
    }
}

fn emulator_width(text: &str) -> u8 {
    let mut screen = Screen::new(1, 8);
    screen.feed(text.as_bytes());
    screen.cell(0, 0).width
}

pub fn bind_user_socket(path: &Path) -> std::io::Result<UnixListener> {
    bind_user_socket_with(path, || Ok(())).map(|(listener, ())| listener)
}

fn check_socket(path: &Path) -> io::Result<()> {
    match UnixStream::connect(path) {
        Ok(_) => Err(io::ErrorKind::AddrInUse.into()),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            Ok(())
        }
        Err(e) => Err(e),
    }
}

pub fn bind_user_socket_with<T>(
    path: &Path,
    before_publish: impl FnOnce() -> io::Result<T>,
) -> io::Result<(UnixListener, T)> {
    check_socket(path)?;
    let nonce = crate::random_hex(4).ok_or_else(|| io::Error::other("socket nonce unavailable"))?;
    let temp = path.with_file_name(format!(".{nonce}"));
    let listener = UnixListener::bind(&temp)?;
    let result = (|| {
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o600))?;
        // Serialize the last probe and rename, including when the old socket is stale.
        let dir = fs::File::open(path.with_file_name("."))?;
        dir.lock()?;
        check_socket(path)?;
        let state = before_publish()?;
        fs::rename(&temp, path)?;
        Ok((listener, state))
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn dump_rpc(line: &str) -> String {
    match serde_json::from_str::<Value>(line) {
        Ok(value) => value.to_string(),
        Err(_) => json!({}).to_string(),
    }
}

fn parse_hello(request: &str) -> Result<HelloMsg, ()> {
    let value: Value = serde_json::from_str(request).map_err(|_| ())?;
    let proto = value
        .get("proto")
        .and_then(|proto| proto.as_u64())
        .ok_or(())?;
    let token = value
        .get("token")
        .and_then(|token| token.as_str())
        .map(str::to_string);
    let principal = value
        .get("principal")
        .and_then(|principal| principal.as_str())
        .map(str::to_string);
    let caps = value
        .get("caps")
        .and_then(|caps| caps.as_array())
        .map(|caps| {
            caps.iter()
                .filter_map(|cap| cap.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let binding = value
        .get("view")
        .map(|view| {
            Ok::<_, ()>((
                view.as_str().ok_or(())?.to_owned(),
                value["view_token"].as_str().ok_or(())?.to_owned(),
            ))
        })
        .transpose()?;
    Ok(HelloMsg {
        binding,
        proto: u32::try_from(proto).unwrap_or(0),
        token,
        principal,
        caps,
    })
}
