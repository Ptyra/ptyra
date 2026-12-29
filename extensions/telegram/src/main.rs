mod core;
mod telegram;

use crate::core::{Call, Core, In, Out, Pane, Step};
use crate::telegram::{CallError, Incoming};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::io::{FromRawFd, RawFd};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

enum Wire {
    Line(Value),
    Gone,
    Poll {
        gen: u64,
        result: Result<Vec<Value>, CallError>,
    },
    Sent {
        gen: u64,
        pane: Option<String>,
        result: Result<i64, CallError>,
        kind: SendKind,
    },
}

#[derive(Clone)]
enum SendKind {
    Text,
    Ask,
    Edit,
    Answer,
}

#[derive(Clone)]
struct Job {
    gen: u64,
    token: String,
    chat: i64,
    text: String,
    pane: Option<String>,
    ask: Option<String>,
    message_id: i64,
    callback: Option<String>,
    kind: SendKind,
    /// The turn-on of `pane` that this agent text belongs to. It is not sent after a turn-off.
    turn: Option<u64>,
}

/// Which panes have chat on, each with the number of the turn-on it is in.
type Turns = Arc<Mutex<HashMap<String, u64>>>;

struct Hub {
    writer: File,
    inbox: Receiver<Wire>,
    pending: VecDeque<Wire>,
    calls: VecDeque<Value>,
    next: u64,
}

impl Hub {
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        let request = json!({"jsonrpc":"2.0","id": id, "method": method, "params": params});
        let _ = writeln!(self.writer, "{request}");
        let _ = self.writer.flush();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(8) {
            match self.inbox.recv_timeout(Duration::from_millis(50)) {
                Ok(Wire::Gone) => std::process::exit(0),
                Ok(Wire::Line(value)) if value.get("extension_call").is_some() => {
                    self.calls.push_back(value);
                }
                Ok(Wire::Line(value)) => {
                    if value.get("id") == Some(&json!(id)) {
                        return value;
                    }
                }
                Ok(other) => self.pending.push_back(other),
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => return Value::Null,
            }
        }
        Value::Null
    }

    fn drain_calls(&mut self, state: &mut App) {
        while let Some(call) = self.calls.pop_front() {
            answer_call(self, state, call);
        }
    }
}

fn main() {
    let fd: RawFd = std::env::var("PTYRA_EXTENSION_FD")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    let file = unsafe { File::from_raw_fd(fd) };
    let writer = file.try_clone().expect("fd 3");
    let (tx, inbox) = mpsc::channel();
    let reader_tx = tx.clone();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => {
                    let _ = reader_tx.send(Wire::Gone);
                    break;
                }
                Ok(_) => {
                    let value: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
                    let _ = reader_tx.send(Wire::Line(value));
                }
            }
        }
    });

    let gen = Arc::new(AtomicU64::new(1));
    let turns = Turns::default();
    let send_tx = start_sender(tx.clone(), gen.clone(), turns.clone());
    let mut hub = Hub {
        writer,
        inbox,
        pending: VecDeque::new(),
        calls: VecDeque::new(),
        next: 1,
    };

    let mut state = App {
        core: Core::new(),
        token: telegram::load_token(),
        bot: String::new(),
        error: String::new(),
        code: String::new(),
        account: String::new(),
        offset: 0,
        first_poll: true,
        gen,
        poll_offset: Arc::new(AtomicI64::new(0)),
        saved: String::new(),
        last_bus: Instant::now() - Duration::from_secs(1),
        queued: 0,
        send_tx,
        poll_tx: tx,
        cursor: Value::Null,
        save_error: String::new(),
        turns,
        last_turn: 0,
    };

    let saved = telegram::load_state();
    state.offset = saved["offset"].as_i64().unwrap_or(0);
    state.poll_offset.store(state.offset, Ordering::SeqCst);
    if let Some(id) = saved["paired"].as_i64() {
        state.core.restore_paired(id);
    }
    for (kept, field) in [("account", &mut state.account), ("bot", &mut state.bot)] {
        *field = saved[kept].as_str().unwrap_or("").to_string();
    }
    let held: Vec<String> = saved["held"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect();
    if !held.is_empty() && state.core.paired().is_some() {
        state.core.restore_held_ids(held);
    }
    if state.token.is_some() && state.core.paired().is_some() {
        start_poll(&state);
    }

    hub.rpc(
        "extension.register",
        json!({"name":"telegram","methods":["telegram.status","telegram.connect","telegram.forget"]}),
    );
    hub.drain_calls(&mut state);

    loop {
        while let Some(wire) = hub.pending.pop_front() {
            handle_wire(wire, &mut hub, &mut state);
        }
        let wait = if state.core.paired().is_some() || state.core.pairing() {
            Some(Duration::from_millis(500))
        } else {
            None
        };
        let got = match wait {
            Some(limit) => hub.inbox.recv_timeout(limit),
            None => hub.inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match got {
            Ok(wire) => handle_wire(wire, &mut hub, &mut state),
            Err(RecvTimeoutError::Timeout) => {}
            Err(_) => std::process::exit(0),
        }
        while let Ok(wire) = hub.inbox.try_recv() {
            handle_wire(wire, &mut hub, &mut state);
        }
        hub.drain_calls(&mut state);
        after_wake(&mut hub, &mut state);
        hub.drain_calls(&mut state);
    }
}

struct App {
    core: Core,
    token: Option<String>,
    bot: String,
    error: String,
    code: String,
    account: String,
    offset: i64,
    first_poll: bool,
    gen: Arc<AtomicU64>,
    poll_offset: Arc<AtomicI64>,
    saved: String,
    last_bus: Instant,
    queued: usize,
    send_tx: Sender<Job>,
    poll_tx: Sender<Wire>,
    cursor: Value,
    save_error: String,
    turns: Turns,
    last_turn: u64,
}

fn handle_wire(wire: Wire, hub: &mut Hub, state: &mut App) {
    match wire {
        Wire::Gone => std::process::exit(0),
        Wire::Line(value) if value.get("extension_call").is_some() => {
            answer_call(hub, state, value);
        }
        Wire::Line(_) => {}
        Wire::Poll { gen, result } => {
            if gen != state.gen.load(Ordering::SeqCst) {
                return;
            }
            on_poll(hub, state, result);
        }
        Wire::Sent {
            gen,
            pane,
            result,
            kind,
        } => {
            state.queued = state.queued.saturating_sub(1);
            if gen != state.gen.load(Ordering::SeqCst) {
                return;
            }
            match result {
                Ok(id) => {
                    state.error.clear();
                    if matches!(kind, SendKind::Text | SendKind::Ask) {
                        if let Some(pane) = pane {
                            state.core.remember(id, pane);
                        }
                    }
                }
                Err(CallError::Api(message)) => state.error = message,
                Err(_) => state.error = "Telegram is unreachable".into(),
            }
        }
    }
}

fn after_wake(hub: &mut Hub, state: &mut App) {
    let now = telegram::now_secs();
    if state.core.pairing() {
        let _ = state.core.tick(now);
        if let Some(error) = state.core.pairing_error() {
            state.error = error.to_string();
            state.code.clear();
            bump_gen(state);
        }
    }
    if state.core.paired().is_some() && state.last_bus.elapsed() >= Duration::from_millis(500) {
        state.last_bus = Instant::now();
        refresh_panes(hub, state);
        if state.cursor.is_null() {
            state.cursor =
                hub.rpc("events.subscribe", json!({"filter":"agents"}))["result"]["cursor"].clone();
        }
        let events = hub.rpc(
            "events.subscribe",
            json!({"filter":"agents","since": state.cursor}),
        );
        if let Some(next) = events["result"]["cursor"].as_u64() {
            state.cursor = json!(next);
        }
        for event in events["result"]["events"].as_array().into_iter().flatten() {
            let step = state.core.event(&event["body"], now);
            let pane = event["body"]["pane"].as_str().unwrap_or("");
            let turn = state.turns.lock().unwrap().get(pane).copied();
            if turn.is_some() {
                deliver_turn(state, step, turn);
            }
        }
        let step = state.core.tick(now);
        run_calls(hub, state, &step, now);
        deliver(state, step);
        persist_ok(state);
    } else if state.core.paired().is_some() {
        let step = state.core.tick(now);
        run_calls(hub, state, &step, now);
        deliver(state, step);
        persist_ok(state);
    }
}

fn answer_call(hub: &mut Hub, state: &mut App, value: Value) {
    let call = &value["extension_call"];
    let id = call.get("id").cloned().unwrap_or(Value::Null);
    let method = call["method"].as_str().unwrap_or("");
    let params = call.get("params").cloned().unwrap_or(json!({}));
    let reply = match method {
        "telegram.status" => {
            json!({"extension_reply":{"id": id, "result": status(state)}})
        }
        "telegram.connect" => match connect(state, &params) {
            Ok(result) => json!({"extension_reply":{"id": id, "result": result}}),
            Err(message) => json!({"extension_reply":{"id": id, "error": message}}),
        },
        "telegram.forget" => {
            state.bot.clear();
            state.error.clear();
            state.code.clear();
            state.account.clear();
            state.core.forget();
            bump_gen(state);
            let saved = persist(state).is_ok();
            if telegram::delete_token().is_ok() && saved {
                state.token = None;
                state.save_error.clear();
                json!({"extension_reply":{"id": id, "result": {"state": "off"}}})
            } else {
                // The token stays in memory so the setup screen still offers Forget.
                state.save_error =
                    "Could not remove the saved connection. Try Forget again.".into();
                json!({"extension_reply":{"id": id, "error": state.save_error}})
            }
        }
        _ => json!({"extension_reply":{"id": id, "error": "Rejected"}}),
    };
    let _ = writeln!(hub.writer, "{reply}");
    let _ = hub.writer.flush();
}

fn shown_error(state: &App) -> Option<&str> {
    if !state.save_error.is_empty() {
        Some(&state.save_error)
    } else if !state.error.is_empty() {
        Some(&state.error)
    } else {
        None
    }
}

fn status(state: &App) -> Value {
    if state.token.is_none() {
        return json!({"state":"off"});
    }
    if let Some(id) = state.core.paired() {
        let account = if state.account.is_empty() {
            id.to_string()
        } else {
            state.account.clone()
        };
        let mut body = json!({"state":"connected","bot": state.bot, "account": account});
        if let Some(error) = shown_error(state) {
            body["error"] = json!(error);
        }
        return body;
    }
    if state.core.pairing() {
        let mut body = json!({"state":"pairing","bot": state.bot, "code": state.code});
        if let Some(error) = shown_error(state) {
            body["error"] = json!(error);
        }
        return body;
    }
    if let Some(error) = shown_error(state) {
        return json!({"state":"error","bot": state.bot, "error": error});
    }
    if let Some(error) = state.core.pairing_error() {
        return json!({"state":"error","bot": state.bot, "error": error});
    }
    json!({"state":"error","bot": state.bot, "error": "Not paired yet. Connect again for a new code."})
}

fn connect(state: &mut App, params: &Value) -> Result<Value, String> {
    let secret = params["bot_token"].as_str().unwrap_or("").trim();
    if secret.is_empty() {
        return Err("Missing token".into());
    }
    let refused = |error| match error {
        CallError::Api(message) => message,
        _ => "Telegram is unreachable".to_string(),
    };
    let name = telegram::get_me(secret).map_err(refused)?;
    let newest = telegram::get_updates(secret, -1, 0).map_err(refused)?;
    let code = telegram::random_code()?;
    // The old account goes first, so a crash or a failed save never pairs it with a new bot.
    telegram::save_state(&json!({"offset": 0}))
        .map_err(|_| "Could not save the connection.".to_string())?;
    state.saved.clear();
    telegram::save_token(secret)?;
    let offset = newest
        .iter()
        .filter_map(|update| update["update_id"].as_i64())
        .max()
        .map(|id| id + 1)
        .unwrap_or(0);
    bump_gen(state);
    state.token = Some(secret.to_string());
    state.bot = name.clone();
    state.error.clear();
    state.code = code.clone();
    state.account.clear();
    state.offset = offset;
    state.poll_offset.store(offset, Ordering::SeqCst);
    state.first_poll = false;
    // Replies from before this pairing are not for the account that pairs next.
    state.cursor = Value::Null;
    state.core.begin_pairing(code.clone(), telegram::now_secs());
    persist_ok(state);
    start_poll(state);
    Ok(json!({"bot": name, "code": code}))
}

fn persist_ok(state: &mut App) {
    if persist(state).is_err() {
        state.save_error = "Could not save the Telegram offset.".into();
    }
}

fn on_poll(hub: &mut Hub, state: &mut App, result: Result<Vec<Value>, CallError>) {
    let updates = match result {
        Ok(updates) => {
            state.error.clear();
            updates
        }
        Err(CallError::Retry(_)) | Err(CallError::Network) => {
            state.error = "Telegram is unreachable".into();
            return;
        }
        Err(CallError::Api(message)) => {
            state.error = message;
            return;
        }
    };
    if state.core.paired().is_some() {
        refresh_panes(hub, state);
    }
    let now = telegram::now_secs();
    let mut skipped = 0u32;
    let gen = state.gen.load(Ordering::SeqCst);
    for update in updates {
        // Handling one update can let a Forget or Connect in. The rest belong to the old bot.
        if state.gen.load(Ordering::SeqCst) != gen {
            return;
        }
        let parsed = telegram::parse_update(&update);
        let update_id = match &parsed {
            Incoming::Text { update_id, .. }
            | Incoming::Tap { update_id, .. }
            | Incoming::Skip { update_id, .. } => *update_id,
        };
        if update_id < state.offset {
            continue;
        }
        let next = update_id + 1;
        let previous = state.offset;
        state.offset = next;
        if persist(state).is_err() {
            state.offset = previous;
            state.save_error = "Could not save the Telegram offset.".into();
            return;
        }
        state.save_error.clear();
        state.poll_offset.store(state.offset, Ordering::SeqCst);
        let date = match &parsed {
            Incoming::Text { date, .. }
            | Incoming::Tap { date, .. }
            | Incoming::Skip { date, .. } => *date,
        };
        if state.first_poll && date > 0 && now.saturating_sub(date) > 300 {
            skipped += 1;
            continue;
        }
        match parsed {
            Incoming::Skip { .. } => {}
            Incoming::Text {
                from,
                text,
                reply_to,
                name,
                ..
            } => {
                let before = state.core.paired();
                let step = state.core.message(
                    In::Text {
                        from,
                        text,
                        reply_to,
                    },
                    now,
                );
                if before.is_none() && state.core.paired() == Some(from) {
                    state.account = name;
                    state.code.clear();
                    let _ = persist(state);
                }
                if let Some(error) = state.core.pairing_error() {
                    state.error = error.to_string();
                    state.code.clear();
                    bump_gen(state);
                }
                if state.core.paired().is_some() {
                    refresh_panes(hub, state);
                }
                run_calls(hub, state, &step, now);
                deliver(state, step);
            }
            Incoming::Tap {
                from,
                id,
                allow,
                callback_id,
                message_id,
                ..
            } => {
                if state.core.paired() != Some(from) {
                    continue;
                }
                enqueue(
                    state,
                    Job {
                        gen: state.gen.load(Ordering::SeqCst),
                        token: state.token.clone().unwrap_or_default(),
                        chat: from,
                        text: String::new(),
                        pane: None,
                        ask: None,
                        message_id: 0,
                        callback: Some(callback_id),
                        kind: SendKind::Answer,
                        turn: None,
                    },
                );
                let step = state.core.message(In::Tap { from, id, allow }, now);
                let decided = run_calls(hub, state, &step, now);
                deliver(state, step);
                if decided {
                    enqueue(
                        state,
                        Job {
                            gen: state.gen.load(Ordering::SeqCst),
                            token: state.token.clone().unwrap_or_default(),
                            chat: from,
                            text: if allow {
                                "Allowed.".into()
                            } else {
                                "Denied.".into()
                            },
                            pane: None,
                            ask: None,
                            message_id,
                            callback: None,
                            kind: SendKind::Edit,
                            turn: None,
                        },
                    );
                } else {
                    enqueue_text(state, from, "That question is closed.", None);
                    enqueue(
                        state,
                        Job {
                            gen: state.gen.load(Ordering::SeqCst),
                            token: state.token.clone().unwrap_or_default(),
                            chat: from,
                            text: String::new(),
                            pane: None,
                            ask: None,
                            message_id,
                            callback: None,
                            kind: SendKind::Edit,
                            turn: None,
                        },
                    );
                }
            }
        }
    }
    if state.first_poll && skipped > 0 {
        if let Some(chat) = state.core.paired() {
            enqueue_text(
                state,
                chat,
                &format!("Skipped {skipped} messages older than 5 minutes."),
                None,
            );
        }
    }
    state.first_poll = false;
}

fn refresh_panes(hub: &mut Hub, state: &mut App) {
    let listed = hub.rpc("pane.list", json!({}));
    hub.drain_calls(state);
    // No answer is not an empty list.
    let Some(rows) = listed["result"].as_array() else {
        return;
    };
    let panes: Vec<Pane> = rows
        .iter()
        .map(|row| Pane {
            id: row["id"].as_str().unwrap_or("").into(),
            title: row["title"].as_str().map(str::to_string),
            agent: row["agent"]["name"].as_str().map(str::to_string),
            state: row["agent"]["state"].as_str().map(str::to_string),
            remote: row["remote"].as_bool().unwrap_or(false),
            ssh: !row["ssh"].is_null(),
        })
        .collect();
    let mut turns = state.turns.lock().unwrap();
    turns.retain(|id, _| panes.iter().any(|pane| pane.remote && pane.id == *id));
    for pane in panes.iter().filter(|pane| pane.remote) {
        turns.entry(pane.id.clone()).or_insert_with(|| {
            state.last_turn += 1;
            state.last_turn
        });
    }
    drop(turns);
    state.core.set_panes(panes);
}

fn run_calls(hub: &mut Hub, state: &mut App, step: &Step, now: u64) -> bool {
    let mut decided = false;
    for call in &step.calls {
        match call {
            Call::Send { pane, text } => {
                let reply = hub.rpc("agent.send", json!({"pane": pane, "text": text}));
                hub.drain_calls(state);
                if reply.get("error").is_some() {
                    let reason = reply["error"]["message"].as_str().unwrap_or("Rejected");
                    let held = state.core.send_result(pane, false, reason, now);
                    deliver(state, held);
                } else {
                    let sent = state.core.send_result(pane, true, "", now);
                    deliver(state, sent);
                }
            }
            Call::Decide { id, allow } => {
                let reply = hub.rpc("agent.decide", json!({"id": id, "allow": allow}));
                hub.drain_calls(state);
                decided = reply.get("error").is_none();
            }
        }
    }
    decided
}

fn deliver(state: &mut App, step: Step) {
    deliver_turn(state, step, None);
}

fn deliver_turn(state: &mut App, step: Step, turn: Option<u64>) {
    let Some(chat) = state.core.paired() else {
        return;
    };
    if state.token.is_none() {
        return;
    }
    for out in step.out {
        match out {
            Out::Say { text, pane } => enqueue(
                state,
                Job {
                    turn,
                    ..text_job(state, chat, &text, pane)
                },
            ),
            Out::Ask { pane, id, text } => enqueue(
                state,
                Job {
                    gen: state.gen.load(Ordering::SeqCst),
                    token: state.token.clone().unwrap_or_default(),
                    chat,
                    text,
                    pane: Some(pane),
                    ask: Some(id),
                    message_id: 0,
                    callback: None,
                    kind: SendKind::Ask,
                    turn,
                },
            ),
            Out::Close { text, .. } => {
                if !text.is_empty() {
                    enqueue_text(state, chat, &text, None);
                }
            }
        }
    }
}

fn text_job(state: &App, chat: i64, text: &str, pane: Option<String>) -> Job {
    Job {
        gen: state.gen.load(Ordering::SeqCst),
        token: state.token.clone().unwrap_or_default(),
        chat,
        text: text.to_string(),
        pane,
        ask: None,
        message_id: 0,
        callback: None,
        kind: SendKind::Text,
        turn: None,
    }
}

fn enqueue_text(state: &mut App, chat: i64, text: &str, pane: Option<String>) {
    let job = text_job(state, chat, text, pane);
    enqueue(state, job);
}

fn enqueue(state: &mut App, job: Job) {
    if job.token.is_empty() {
        return;
    }
    if state.queued >= 200 && matches!(job.kind, SendKind::Text | SendKind::Ask) {
        return;
    }
    state.queued += 1;
    let _ = state.send_tx.send(job);
}

fn persist(state: &mut App) -> Result<(), String> {
    let mut body = json!({"offset": state.offset, "held": state.core.held_ids()});
    if !state.bot.is_empty() {
        body["bot"] = json!(state.bot);
    }
    if let Some(id) = state.core.paired() {
        body["paired"] = json!(id);
        if !state.account.is_empty() {
            body["account"] = json!(state.account);
        }
    }
    let text = body.to_string();
    if text == state.saved {
        return Ok(());
    }
    telegram::save_state(&body).map_err(|e| e.to_string())?;
    state.saved = text;
    state.save_error.clear();
    Ok(())
}

fn bump_gen(state: &mut App) {
    state.gen.fetch_add(1, Ordering::SeqCst);
}

fn start_poll(state: &App) {
    let Some(token) = state.token.clone() else {
        return;
    };
    let gen = state.gen.load(Ordering::SeqCst);
    let current = state.gen.clone();
    let offset = state.poll_offset.clone();
    let tx = state.poll_tx.clone();
    std::thread::spawn(move || {
        let mut backoff = 1u64;
        loop {
            if current.load(Ordering::SeqCst) != gen {
                break;
            }
            let off = offset.load(Ordering::SeqCst);
            match telegram::get_updates(&token, off, 25) {
                Ok(updates) => {
                    backoff = 1;
                    let any = !updates.is_empty();
                    if tx
                        .send(Wire::Poll {
                            gen,
                            result: Ok(updates),
                        })
                        .is_err()
                    {
                        break;
                    }
                    // Telegram repeats updates until the offset moves, which waits on a save.
                    let sent = Instant::now();
                    while any
                        && offset.load(Ordering::SeqCst) == off
                        && sent.elapsed() < Duration::from_secs(5)
                    {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
                Err(err) => {
                    let wait = match &err {
                        CallError::Retry(secs) => (*secs).min(60),
                        _ => backoff,
                    };
                    let _ = tx.send(Wire::Poll {
                        gen,
                        result: Err(err),
                    });
                    std::thread::sleep(Duration::from_secs(wait.max(1)));
                    backoff = (backoff * 2).min(60);
                }
            }
        }
    });
}

fn start_sender(tx: Sender<Wire>, current: Arc<AtomicU64>, turns: Turns) -> Sender<Job> {
    let (job_tx, job_rx) = mpsc::channel::<Job>();
    std::thread::spawn(move || {
        let mut backoff = 1u64;
        while let Ok(job) = job_rx.recv() {
            loop {
                // Forget and a new token drop what was waiting for the old chat, and turning
                // chat off drops what that pane's agent said.
                let off = job.turn.is_some()
                    && job.turn
                        != job
                            .pane
                            .as_ref()
                            .and_then(|pane| turns.lock().unwrap().get(pane).copied());
                if off || current.load(Ordering::SeqCst) != job.gen {
                    let _ = tx.send(Wire::Sent {
                        gen: job.gen,
                        pane: None,
                        result: Ok(0),
                        kind: SendKind::Edit,
                    });
                    break;
                }
                let result = match job.kind {
                    SendKind::Text => telegram::send_text(&job.token, job.chat, &job.text),
                    SendKind::Ask => telegram::send_ask(
                        &job.token,
                        job.chat,
                        &job.text,
                        job.ask.as_deref().unwrap_or(""),
                    ),
                    SendKind::Edit => {
                        telegram::close_ask(&job.token, job.chat, job.message_id, &job.text)
                            .map(|_| 0)
                    }
                    SendKind::Answer => {
                        telegram::answer_callback(
                            &job.token,
                            job.callback.as_deref().unwrap_or(""),
                        );
                        Ok(0)
                    }
                };
                match result {
                    Ok(id) => {
                        backoff = 1;
                        let _ = tx.send(Wire::Sent {
                            gen: job.gen,
                            pane: job.pane.clone(),
                            result: Ok(id),
                            kind: job.kind.clone(),
                        });
                        break;
                    }
                    Err(CallError::Api(message)) => {
                        let _ = tx.send(Wire::Sent {
                            gen: job.gen,
                            pane: job.pane.clone(),
                            result: Err(CallError::Api(message)),
                            kind: job.kind.clone(),
                        });
                        break;
                    }
                    Err(CallError::Retry(wait)) => {
                        std::thread::sleep(Duration::from_secs(wait.clamp(1, 60)));
                    }
                    Err(CallError::Network) => {
                        std::thread::sleep(Duration::from_secs(backoff));
                        backoff = (backoff * 2).min(60);
                    }
                }
            }
        }
    });
    job_tx
}
