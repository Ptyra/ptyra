//! Grid socket session. One dirty frame per client. Scrollback is pull.

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::{fs, io};

use serde::Serialize;
use serde_json::Value;

use crate::blocks::Tail;

const PROTO: u32 = 1;
const DIFF_CAP: usize = 1024;
const LAG: u64 = 30;
const ACK_WAIT_MS: u64 = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    Rejected,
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
pub struct Flushed {
    pub kind: String,
    pub text: String,
    pub seq: u64,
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
}

pub struct Grid {
    pane: String,
    next_conn: u64,
    clients: Vec<Client>,
    account: Option<String>,
    raw: HashMap<String, Tail>,
}

impl Grid {
    pub fn open(pane: &str) -> Self {
        Self {
            pane: pane.to_string(),
            next_conn: 1,
            clients: Vec::new(),
            account: None,
            raw: HashMap::new(),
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
        });
        let caps_accepted = self
            .clients
            .last()
            .map(|client| client.caps.clone())
            .unwrap_or_default();
        Ok(Welcome {
            proto: PROTO,
            server_version: env!("CARGO_PKG_VERSION").to_string(),
            connection_id: id,
            caps_accepted,
        })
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

    pub fn forget_output(&mut self, pane: &str) {
        self.raw.remove(pane);
    }

    pub fn append_output(&mut self, pane: &str, bytes: &[u8]) {
        self.raw.entry(pane.to_owned()).or_default().push(bytes);
    }

    /// Output from `raw_off` on, and where it really starts: older bytes are not kept.
    pub fn pane_scrollback(&self, pane: &str, raw_off: u64, max_bytes: u64) -> (u64, Vec<u8>) {
        let Some(raw) = self.raw.get(pane) else {
            return (raw_off, vec![]);
        };
        let clamp = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
        let (start, _) = raw.slice(clamp(raw_off), usize::MAX);
        let (_, bytes) = raw.slice(start, start.saturating_add(clamp(max_bytes)));
        (start as u64, bytes.to_vec())
    }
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
