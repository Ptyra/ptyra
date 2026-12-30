mod slack;
mod socket;

use crate::slack::CallError;
use crate::socket::{SockCmd, SockMsg};
use chat_core::{Call, Core, Hub, HubMsg, In, Out, Pane, Step, Style};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

enum Extra {
    Sock {
        team: String,
        gen: u64,
        msg: SockMsg,
    },
    Connected {
        call: Value,
        app: String,
        bot: String,
        found: Result<(String, String, String), String>,
    },
    Catchup {
        team: String,
        gen: u64,
        seq: u64,
        rows: Result<Vec<Value>, CallError>,
    },
    Sent {
        team: String,
        gen: u64,
        pane: Option<String>,
        thread: Option<String>,
        result: Result<String, CallError>,
    },
}

type Wire = HubMsg<Extra>;

#[derive(Clone)]
enum SendKind {
    Text,
    Ask,
    Edit,
}

#[derive(Clone)]
struct Job {
    gen: u64,
    team: String,
    token: String,
    channel: String,
    text: String,
    notice: String,
    pane: Option<String>,
    ask: Option<String>,
    ts: String,
    thread: Option<String>,
    kind: SendKind,
    turn: Option<u64>,
}

type Turns = Arc<Mutex<HashMap<String, u64>>>;

struct Space {
    id: String,
    name: String,
    bot: String,
    account: String,
    app: String,
    token: String,
    core: Core,
    code: String,
    error: String,
    save_error: String,
    channel: String,
    floor: String,
    /// Every message up to this one was read, so catching up starts here.
    since: String,
    handled: Vec<String>,
    threads: Vec<String>,
    last_from: HashMap<String, String>,
    gen: Arc<AtomicU64>,
    live: Arc<AtomicBool>,
    sock: Option<Sender<SockCmd>>,
    send_tx: Sender<Job>,
    turns: Turns,
    last_turn: u64,
    cursor: Value,
    up: bool,
    /// Messages may be missing since the connection last dropped.
    behind: bool,
    /// Counts connections, so catching up that began before a drop does not settle it.
    seq: u64,
    catching_up: bool,
    next_try: Instant,
    queued: usize,
    /// What `slack.json` holds for this workspace.
    saved: Value,
}

struct App {
    spaces: Vec<Space>,
    last_bus: Instant,
    tx: Sender<Wire>,
}

fn main() {
    let (mut hub, tx) = Hub::<Extra>::open();
    let sock_tx = tx.clone();
    let mut state = App {
        spaces: Vec::new(),
        last_bus: Instant::now() - Duration::from_secs(1),
        tx,
    };
    restore(&mut state, sock_tx);
    hub.rpc(
        "extension.register",
        json!({"name":"slack","methods":["slack.status","slack.connect","slack.forget"]}),
    );
    let cursor = latest_event(&mut hub);
    for space in &mut state.spaces {
        space.cursor = cursor.clone();
    }
    drain_calls(&mut hub, &mut state);

    loop {
        while let Some(wire) = hub.pop_pending() {
            handle_wire(wire, &mut hub, &mut state);
        }
        let wait = if state
            .spaces
            .iter()
            .any(|space| space.core.paired().is_some() || space.core.pairing())
        {
            Duration::from_millis(200)
        } else {
            Duration::from_millis(500)
        };
        let got = hub.recv_timeout(wait);
        match got {
            Ok(wire) => handle_wire(wire, &mut hub, &mut state),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => std::process::exit(0),
        }
        while let Ok(wire) = hub.try_recv() {
            handle_wire(wire, &mut hub, &mut state);
        }
        drain_calls(&mut hub, &mut state);
        after_wake(&mut hub, &mut state);
        drain_calls(&mut hub, &mut state);
    }
}

fn latest_event(hub: &mut Hub<Extra>) -> Value {
    hub.rpc("events.subscribe", json!({"filter":"agents"}))["result"]["cursor"].clone()
}

fn drain_calls(hub: &mut Hub<Extra>, state: &mut App) {
    for call in hub.take_calls() {
        answer_call(hub, state, call);
    }
}

fn restore(state: &mut App, tx: Sender<Wire>) {
    let saved = slack::load_state();
    for row in saved["workspaces"].as_array().into_iter().flatten() {
        let id = row["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() {
            continue;
        }
        let tokens = slack::load_tokens(&id);
        let mut space = new_space(id.clone(), tx.clone());
        space.name = row["name"].as_str().unwrap_or("").to_string();
        space.bot = row["bot"].as_str().unwrap_or("").to_string();
        space.account = row["account"].as_str().unwrap_or("").to_string();
        space.channel = row["channel"].as_str().unwrap_or("").to_string();
        space.floor = row["floor"].as_str().unwrap_or("").to_string();
        space.since = row["since"].as_str().unwrap_or(&space.floor).to_string();
        space.handled = strings(&row["handled"]);
        space.threads = strings(&row["threads"]);
        if let Some(paired) = row["paired"].as_str() {
            space.core.restore_paired(paired.to_string());
        }
        let held = strings(&row["held"]);
        if !held.is_empty() && space.core.paired().is_some() {
            space.core.restore_held_ids(held);
        }
        space.saved = row.clone();
        if let Some((app, token)) = tokens {
            space.app = app;
            space.token = token;
            start_socket(&mut space, tx.clone());
        } else {
            space.error = "The saved tokens could not be read. Connect again.".into();
        }
        state.spaces.push(space);
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_str().map(str::to_string))
        .collect()
}

fn new_space(id: String, tx: Sender<Wire>) -> Space {
    let gen = Arc::new(AtomicU64::new(1));
    let turns = Turns::default();
    let send_tx = start_sender(tx, gen.clone(), turns.clone());
    Space {
        id: id.clone(),
        name: String::new(),
        bot: String::new(),
        account: String::new(),
        app: String::new(),
        token: String::new(),
        core: Core::new(Style {
            chat: format!("slack/{id}"),
            prefix: "",
            say_cap: 3_000,
            ask_cap: 3_000,
        }),
        code: String::new(),
        error: String::new(),
        save_error: String::new(),
        channel: String::new(),
        floor: String::new(),
        since: String::new(),
        handled: Vec::new(),
        threads: Vec::new(),
        last_from: HashMap::new(),
        gen,
        live: Arc::new(AtomicBool::new(true)),
        sock: None,
        send_tx,
        turns,
        last_turn: 0,
        cursor: Value::Null,
        up: false,
        behind: true,
        seq: 0,
        catching_up: false,
        next_try: Instant::now(),
        queued: 0,
        saved: Value::Null,
    }
}

fn start_socket(space: &mut Space, tx: Sender<Wire>) {
    space.live.store(true, Ordering::SeqCst);
    let inbox_tx = tx;
    let (msg_tx, msg_rx) = mpsc::channel();
    thread::spawn(move || {
        while let Ok((team, gen, msg)) = msg_rx.recv() {
            if inbox_tx
                .send(HubMsg::Extra(Extra::Sock { team, gen, msg }))
                .is_err()
            {
                break;
            }
        }
    });
    space.sock = Some(socket::start(
        space.id.clone(),
        space.gen.load(Ordering::SeqCst),
        space.gen.clone(),
        space.app.clone(),
        space.live.clone(),
        msg_tx,
    ));
}

fn stop_space(space: &mut Space) {
    space.live.store(false, Ordering::SeqCst);
    space.gen.fetch_add(1, Ordering::SeqCst);
    if let Some(sock) = space.sock.take() {
        let _ = sock.send(SockCmd::Stop);
    }
}

fn handle_wire(wire: Wire, hub: &mut Hub<Extra>, state: &mut App) {
    match wire {
        HubMsg::Gone => std::process::exit(0),
        HubMsg::Line(value) if value.get("extension_call").is_some() => {
            answer_call(hub, state, value);
        }
        HubMsg::Line(_) => {}
        HubMsg::Extra(Extra::Sock { team, gen, msg }) => on_sock(hub, state, &team, gen, msg),
        HubMsg::Extra(Extra::Connected {
            call,
            app,
            bot,
            found,
        }) => {
            let result = found.and_then(|found| connected(hub, state, &app, &bot, found));
            reply_call(hub, &call, result);
        }
        HubMsg::Extra(Extra::Catchup {
            team,
            gen,
            seq,
            rows,
        }) => on_catchup(hub, state, &team, gen, seq, rows),
        HubMsg::Extra(Extra::Sent {
            team,
            gen,
            pane,
            thread,
            result,
        }) => on_sent(state, &team, gen, pane, thread, result),
    }
}

fn space_mut<'a>(state: &'a mut App, team: &str) -> Option<&'a mut Space> {
    state.spaces.iter_mut().find(|space| space.id == team)
}

fn on_sock(hub: &mut Hub<Extra>, state: &mut App, team: &str, gen: u64, msg: SockMsg) {
    let Some(space) = space_mut(state, team) else {
        return;
    };
    if space.gen.load(Ordering::SeqCst) != gen {
        return;
    }
    match msg {
        SockMsg::Hello => {
            space.error.clear();
            space.up = true;
            space.behind = true;
            space.seq += 1;
            space.next_try = Instant::now();
        }
        SockMsg::Down(why) => {
            space.up = false;
            space.behind = true;
            space.error = why;
        }
        SockMsg::Envelope(value) => on_envelope(hub, state, team, value),
    }
}

fn start_catchup(space: &mut Space, tx: Sender<Wire>) {
    space.catching_up = true;
    let team = space.id.clone();
    let gen = space.gen.load(Ordering::SeqCst);
    let seq = space.seq;
    let token = space.token.clone();
    let channel = space.channel.clone();
    let oldest = space.since.clone();
    let threads = space.threads.clone();
    thread::spawn(move || {
        let result = (|| {
            let mut rows = slack::history(&token, &channel, &oldest)?;
            for ts in threads {
                match slack::replies(&token, &channel, &ts, &oldest) {
                    Ok(found) => rows.extend(found),
                    // A thread the person deleted must not stop the rest.
                    Err(CallError::Api(_)) => {}
                    Err(error) => return Err(error),
                }
            }
            Ok(rows)
        })();
        let _ = tx.send(HubMsg::Extra(Extra::Catchup {
            team,
            gen,
            seq,
            rows: result,
        }));
    });
}

fn on_catchup(
    hub: &mut Hub<Extra>,
    state: &mut App,
    team: &str,
    gen: u64,
    seq: u64,
    rows: Result<Vec<Value>, CallError>,
) {
    let Some(space) = space_mut(state, team) else {
        return;
    };
    if space.gen.load(Ordering::SeqCst) != gen {
        return;
    }
    space.catching_up = false;
    let mut rows = match rows {
        Ok(rows) => rows,
        Err(error) => {
            let wait = match error {
                CallError::Retry(wait) => wait,
                _ => 5,
            };
            space.next_try = Instant::now() + Duration::from_secs(wait);
            space.error = slack::refused(error);
            return;
        }
    };
    let since = space.since.clone();
    let channel = space.channel.clone();
    rows.retain(|row| row["ts"].as_str().is_some_and(|ts| ts > since.as_str()));
    rows.sort_by(|a, b| a["ts"].as_str().cmp(&b["ts"].as_str()));
    let mut skipped = 0u32;
    let mut failed = false;
    for row in &rows {
        let mut event = row.clone();
        event["channel_type"] = json!("im");
        event["channel"] = json!(channel);
        match handle_message(hub, state, team, &event, None) {
            Took::Yes => {}
            Took::TooOld => skipped += 1,
            Took::NotSaved => {
                failed = true;
                break;
            }
        }
    }
    let Some(space) = space_mut(state, team) else {
        return;
    };
    if failed {
        space.next_try = Instant::now() + Duration::from_secs(5);
    } else {
        space.behind = space.seq != seq;
        if let Some(ts) = rows.last().and_then(|row| row["ts"].as_str()) {
            space.since = ts.to_string();
        }
        save_space(space);
    }
    if skipped > 0 {
        tell_skipped(space, skipped);
    }
}

fn tell_skipped(space: &mut Space, count: u32) {
    let what = if count == 1 { "message" } else { "messages" };
    let text = format!("Skipped {count} {what} older than 5 minutes.");
    enqueue(space, text_job(space, &text, None));
}

fn on_envelope(hub: &mut Hub<Extra>, state: &mut App, team: &str, envelope: Value) {
    let envelope_id = envelope["envelope_id"].as_str().unwrap_or("").to_string();
    let kind = envelope["type"].as_str().unwrap_or("");
    if kind == "events_api" {
        let payload_team = envelope["payload"]["team_id"].as_str().unwrap_or("");
        if payload_team != team {
            if let Some(space) = space_mut(state, team) {
                space.error = "These tokens belong to different workspaces".into();
                ack(space, &envelope_id);
            }
            return;
        }
        let event = envelope["payload"]["event"].clone();
        let took = handle_message(hub, state, team, &event, Some(&envelope_id));
        if let (Took::TooOld, Some(space)) = (took, space_mut(state, team)) {
            tell_skipped(space, 1);
        }
        return;
    }
    if kind == "interactive" {
        handle_tap(hub, state, team, &envelope);
    } else if let Some(space) = space_mut(state, team) {
        ack(space, &envelope_id);
    }
}

enum Took {
    /// Handled now or before, or not for ptyra.
    Yes,
    TooOld,
    /// Not written down as handled, so not acted on and not acknowledged.
    NotSaved,
}

fn handle_message(
    hub: &mut Hub<Extra>,
    state: &mut App,
    team: &str,
    event: &Value,
    envelope_id: Option<&str>,
) -> Took {
    let ts = event["ts"].as_str().unwrap_or("").to_string();
    let Some(space) = space_mut(state, team) else {
        return Took::Yes;
    };
    let new = !ts.is_empty() && usable(space, event) && !already(space, &ts);
    if new && !mark(space, &ts) {
        return Took::NotSaved;
    }
    if let Some(id) = envelope_id {
        ack(space, id);
    }
    if !new {
        return Took::Yes;
    }
    if too_old(&ts, slack::now_secs()) {
        return Took::TooOld;
    }
    let paired = space.core.paired().is_some();
    let now = slack::now_secs();
    if paired {
        refresh_one(hub, state, team);
    }
    let (step, just_paired) = {
        let Some(space) = space_mut(state, team) else {
            return Took::Yes;
        };
        let from = event["user"].as_str().unwrap_or("").to_string();
        let text = slack::undo(event["text"].as_str().unwrap_or(""));
        let thread = event["thread_ts"].as_str().filter(|parent| *parent != ts);
        let reply_to = thread.map(str::to_string);
        let before = space.core.paired().map(str::to_string);
        let step = space.core.message(
            In::Text {
                from: from.clone(),
                text,
                reply_to,
            },
            now,
        );
        let just_paired = before.is_none() && space.core.paired() == Some(from.as_str());
        if just_paired {
            space.account = from;
            space.code.clear();
            space.error.clear();
            space.channel = event["channel"].as_str().unwrap_or("").to_string();
            space.floor = ts.clone();
            space.since = ts.clone();
            space.behind = false;
        }
        if let Some(error) = space.core.pairing_error() {
            space.error = error.to_string();
            space.code.clear();
        }
        // What a pane says next goes where the person last wrote about it, and a reply in that
        // thread is for that pane.
        let sent = step.calls.iter().filter_map(|call| match call {
            Call::Send { pane, .. } => Some(pane),
            Call::Decide { .. } => None,
        });
        let said = step.out.iter().filter_map(|out| match out {
            Out::Say { pane, .. } => pane.as_ref(),
            _ => None,
        });
        for pane in sent.chain(said).cloned().collect::<Vec<_>>() {
            if let Some(thread) = thread {
                space.last_from.insert(pane.clone(), thread.to_string());
            } else {
                space.last_from.remove(&pane);
            }
            know_thread(space, thread.unwrap_or(&ts), pane);
        }
        (step, just_paired)
    };
    if just_paired {
        if let Some(space) = space_mut(state, team) {
            save_space(space);
        }
        refresh_one(hub, state, team);
    }
    run_step(hub, state, team, step);
    Took::Yes
}

fn know_thread(space: &mut Space, ts: &str, pane: String) {
    space.core.remember(ts.to_string(), pane);
    space.threads.retain(|old| old != ts);
    space.threads.push(ts.to_string());
    if space.threads.len() > 20 {
        space.threads.remove(0);
    }
}

fn handle_tap(hub: &mut Hub<Extra>, state: &mut App, team: &str, envelope: &Value) {
    let envelope_id = envelope["envelope_id"].as_str().unwrap_or("").to_string();
    let payload = &envelope["payload"];
    let tap_team = payload["team"]["id"]
        .as_str()
        .or_else(|| payload["user"]["team_id"].as_str())
        .unwrap_or("");
    let Some(space) = space_mut(state, team) else {
        return;
    };
    if tap_team != team {
        space.error = "These tokens belong to different workspaces".into();
        ack(space, &envelope_id);
        return;
    }
    let user = payload["user"]["id"].as_str().unwrap_or("");
    let channel = payload["channel"]["id"].as_str().unwrap_or("");
    let value = payload["actions"][0]["value"].as_str().unwrap_or("");
    let ts = payload["message"]["ts"].as_str().unwrap_or("");
    let (id, allow) = match value.split_once(':') {
        Some(("allow", id)) => (id.to_string(), true),
        Some(("deny", id)) => (id.to_string(), false),
        _ => (String::new(), false),
    };
    let key = format!("tap:{envelope_id}");
    let new = !id.is_empty()
        && space.core.paired() == Some(user)
        && channel == space.channel
        && !already(space, &key);
    if new && !mark(space, &key) {
        return;
    }
    ack(space, &envelope_id);
    if !new {
        return;
    }
    let step = space.core.message(
        In::Tap {
            from: user.to_string(),
            id,
            allow,
        },
        slack::now_secs(),
    );
    let decided = run_calls(hub, state, team, &step);
    deliver(state, team, step);
    if let Some(space) = space_mut(state, team) {
        let text = if decided {
            if allow {
                "Allowed.".into()
            } else {
                "Denied.".into()
            }
        } else {
            "That question is closed.".into()
        };
        enqueue(
            space,
            Job {
                gen: space.gen.load(Ordering::SeqCst),
                team: space.id.clone(),
                token: space.token.clone(),
                channel: space.channel.clone(),
                text,
                notice: String::new(),
                pane: None,
                ask: None,
                ts: ts.to_string(),
                thread: None,
                kind: SendKind::Edit,
                turn: None,
            },
        );
    }
}

fn usable(space: &Space, event: &Value) -> bool {
    if event["type"].as_str() != Some("message") {
        return false;
    }
    if event.get("subtype").is_some() || event.get("bot_id").is_some() {
        return false;
    }
    if event["channel_type"].as_str() != Some("im") {
        return false;
    }
    if space.core.paired().is_some() {
        if event["user"].as_str() != space.core.paired() {
            return false;
        }
        if !space.channel.is_empty() && event["channel"].as_str() != Some(space.channel.as_str()) {
            return false;
        }
    }
    event["text"].as_str().is_some_and(|text| !text.is_empty())
}

fn already(space: &Space, ts: &str) -> bool {
    if !space.floor.is_empty() && ts <= space.floor.as_str() && !ts.starts_with("tap:") {
        return true;
    }
    space.handled.iter().any(|old| old == ts)
}

fn too_old(ts: &str, now: u64) -> bool {
    let at = slack::ts_secs(ts);
    at > 0 && now.saturating_sub(at) > 300
}

/// Writes the message down as handled. If that fails it is as if it never came.
fn mark(space: &mut Space, ts: &str) -> bool {
    let old = (space.handled.clone(), space.since.clone());
    space.handled.push(ts.to_string());
    if space.handled.len() > 200 {
        space.handled.remove(0);
    }
    if !space.behind && !ts.starts_with("tap:") && ts > space.since.as_str() {
        space.since = ts.to_string();
    }
    if save_space(space) {
        return true;
    }
    (space.handled, space.since) = old;
    false
}

fn ack(space: &Space, envelope_id: &str) {
    if envelope_id.is_empty() {
        return;
    }
    if let Some(sock) = &space.sock {
        let _ = sock.send(SockCmd::Ack(envelope_id.to_string()));
    }
}

fn after_wake(hub: &mut Hub<Extra>, state: &mut App) {
    let now = slack::now_secs();
    let teams: Vec<String> = state.spaces.iter().map(|space| space.id.clone()).collect();
    for team in teams {
        if let Some(space) = space_mut(state, &team) {
            if space.core.pairing() {
                let _ = space.core.tick(now);
                if let Some(error) = space.core.pairing_error() {
                    space.error = error.to_string();
                    space.code.clear();
                }
            }
        }
        let tx = state.tx.clone();
        if let Some(space) = space_mut(state, &team) {
            let waiting = space.up && space.behind && !space.catching_up;
            if waiting && space.core.paired().is_some() && space.next_try <= Instant::now() {
                start_catchup(space, tx);
            }
        }
        let paired = space_mut(state, &team).is_some_and(|space| space.core.paired().is_some());
        if paired && state.last_bus.elapsed() >= Duration::from_millis(500) {
            refresh_one(hub, state, &team);
            poll_events(hub, state, &team, now);
        } else if paired {
            let step = space_mut(state, &team).map(|space| space.core.tick(now));
            if let Some(step) = step {
                run_step(hub, state, &team, step);
            }
        }
    }
    if state.last_bus.elapsed() >= Duration::from_millis(500) {
        state.last_bus = Instant::now();
    }
}

fn poll_events(hub: &mut Hub<Extra>, state: &mut App, team: &str, now: u64) {
    let chat = format!("slack/{team}");
    refresh_one(hub, state, team);
    let mut since = space_mut(state, team).map_or(Value::Null, |space| space.cursor.clone());
    if since.is_null() {
        since = latest_event(hub);
    }
    let events = hub.rpc(
        "events.subscribe",
        json!({"filter":"agents","since": since}),
    );
    drain_calls(hub, state);
    if let Some(next) = events["result"]["cursor"].as_u64() {
        if let Some(space) = space_mut(state, team) {
            space.cursor = json!(next);
        }
    }
    for event in events["result"]["events"].as_array().into_iter().flatten() {
        if event["body"]["to"].as_str() != Some(chat.as_str()) {
            continue;
        }
        let pane = event["body"]["pane"].as_str().unwrap_or("").to_string();
        let Some(space) = space_mut(state, team) else {
            continue;
        };
        let step = space.core.event(&event["body"], now);
        // A phone shows this on its lock screen, so it never holds what the agent wrote.
        let name = space.core.label(&pane);
        let notice = match event["body"]["kind"].as_str() {
            Some("reply") => format!("{name} is done."),
            Some("question") => format!("{name} asks a question."),
            _ => format!("{name} needs you."),
        };
        let turn = space.turns.lock().unwrap().get(&pane).copied();
        if turn.is_some() {
            deliver_turn(state, team, step, turn, Some(notice));
        }
    }
    let step = space_mut(state, team).map(|space| space.core.tick(now));
    if let Some(step) = step {
        run_step(hub, state, team, step);
    }
    if let Some(space) = space_mut(state, team) {
        save_space(space);
    }
}

fn reply_call(hub: &mut Hub<Extra>, id: &Value, result: Result<Value, String>) {
    hub.reply(&match result {
        Ok(result) => json!({"extension_reply":{"id": id, "result": result}}),
        Err(message) => json!({"extension_reply":{"id": id, "error": message}}),
    });
}

fn answer_call(hub: &mut Hub<Extra>, state: &mut App, value: Value) {
    let call = &value["extension_call"];
    let id = call.get("id").cloned().unwrap_or(Value::Null);
    let method = call["method"].as_str().unwrap_or("");
    let params = call.get("params").cloned().unwrap_or(json!({}));
    let result = match method {
        "slack.status" => Ok(status(state)),
        "slack.connect" => match connect(state, &id, &params) {
            Ok(()) => return,
            Err(message) => Err(message),
        },
        "slack.forget" => forget(state, &params),
        _ => Err("Rejected".into()),
    };
    reply_call(hub, &id, result);
}

fn shown_error(space: &Space) -> Option<&str> {
    if !space.save_error.is_empty() {
        Some(&space.save_error)
    } else if !space.error.is_empty() {
        Some(&space.error)
    } else {
        None
    }
}

fn status(state: &App) -> Value {
    let workspaces: Vec<Value> = state
        .spaces
        .iter()
        .map(|space| {
            let state_name = if space.core.paired().is_some() {
                "connected"
            } else if space.core.pairing() {
                "pairing"
            } else {
                "error"
            };
            let mut body = json!({
                "id": space.id,
                "name": space.name,
                "state": state_name,
                "bot": space.bot,
                "account": if space.account.is_empty() {
                    space.core.paired().unwrap_or("").to_string()
                } else {
                    space.account.clone()
                }
            });
            if space.core.pairing() && !space.code.is_empty() {
                body["code"] = json!(space.code);
            }
            if let Some(error) = shown_error(space) {
                body["error"] = json!(error);
            } else if let Some(error) = space.core.pairing_error() {
                body["error"] = json!(error);
            } else if state_name == "error" {
                body["error"] = json!("Not paired yet. Connect again for a new code.");
            }
            body
        })
        .collect();
    json!({"link": slack::manifest_link(), "workspaces": workspaces})
}

/// Asks Slack on its own thread, so a slow Slack does not hold the other workspaces.
fn connect(state: &App, call: &Value, params: &Value) -> Result<(), String> {
    let app = params["app_token"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    let bot = params["bot_token"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if !slack::tokens_ok(&app, &bot) {
        return Err("Invalid token".into());
    }
    let tx = state.tx.clone();
    let call = call.clone();
    thread::spawn(move || {
        let found = slack::auth_test(&bot)
            .and_then(|found| slack::open_socket(&app).map(|_| found))
            .map_err(slack::refused);
        let _ = tx.send(HubMsg::Extra(Extra::Connected {
            call,
            app,
            bot,
            found,
        }));
    });
    Ok(())
}

fn connected(
    hub: &mut Hub<Extra>,
    state: &mut App,
    app: &str,
    bot: &str,
    (id, name, bot_id): (String, String, String),
) -> Result<Value, String> {
    let code = slack::random_code()?;
    slack::save_tokens(&id, app, bot)?;
    if let Some(index) = state.spaces.iter().position(|space| space.id == id) {
        stop_space(&mut state.spaces[index]);
        state.spaces.remove(index);
    }
    let mut space = new_space(id.clone(), state.tx.clone());
    space.cursor = latest_event(hub);
    space.name = name.clone();
    space.bot = bot_id.clone();
    space.app = app.to_string();
    space.token = bot.to_string();
    space.code = code.clone();
    space.core.begin_pairing(code.clone(), slack::now_secs());
    let saved = save_space(&mut space);
    start_socket(&mut space, state.tx.clone());
    state.spaces.push(space);
    if !saved {
        return Err("Could not save the connection.".into());
    }
    Ok(json!({"id": id, "name": name, "bot": bot_id, "code": code}))
}

/// Stops at once. If something saved could not be removed, the workspace stays listed so Forget
/// can be tried again.
fn forget(state: &mut App, params: &Value) -> Result<Value, String> {
    let id = params["id"].as_str().unwrap_or("");
    let Some(index) = state.spaces.iter().position(|space| space.id == id) else {
        return Err("That workspace is not connected.".into());
    };
    let space = &mut state.spaces[index];
    stop_space(space);
    space.core.forget();
    space.code.clear();
    space.channel.clear();
    let tokens = slack::delete_tokens(id).is_ok();
    if tokens && write_row(id, None).is_ok() {
        state.spaces.remove(index);
        return Ok(json!({}));
    }
    space.error = "Could not remove the saved connection. Try Forget again.".into();
    save_space(space);
    Err(space.error.clone())
}

/// Saves the workspace if anything about it changed.
fn save_space(space: &mut Space) -> bool {
    let row = space_json(space);
    if row == space.saved {
        return true;
    }
    if write_row(&space.id, Some(&row)).is_err() {
        space.save_error = "Could not save the Slack connection.".into();
        return false;
    }
    space.save_error.clear();
    space.saved = row;
    true
}

fn write_row(id: &str, row: Option<&Value>) -> std::io::Result<()> {
    let mut saved = slack::load_state();
    let mut rows = saved["workspaces"].as_array().cloned().unwrap_or_default();
    match (rows.iter().position(|old| old["id"] == id), row) {
        (Some(at), Some(row)) => rows[at] = row.clone(),
        (Some(at), None) => {
            rows.remove(at);
        }
        (None, Some(row)) => rows.push(row.clone()),
        (None, None) => {}
    }
    saved["workspaces"] = json!(rows);
    slack::save_state(&saved)
}

fn space_json(space: &Space) -> Value {
    let mut body = json!({
        "id": space.id,
        "name": space.name,
        "bot": space.bot,
        "channel": space.channel,
        "floor": space.floor,
        "since": space.since,
        "handled": space.handled,
        "threads": space.threads,
        "held": space.core.held_ids()
    });
    if let Some(id) = space.core.paired() {
        body["paired"] = json!(id);
        if !space.account.is_empty() {
            body["account"] = json!(space.account);
        }
    }
    body
}

fn on_this_chat(pane: &Pane, team: &str) -> bool {
    pane.chat.as_deref() == Some(format!("slack/{team}").as_str())
}

fn refresh_one(hub: &mut Hub<Extra>, state: &mut App, team: &str) {
    let listed = hub.rpc("pane.list", json!({}));
    drain_calls(hub, state);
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
            chat: row["remote"].as_str().map(str::to_string),
            ssh: !row["ssh"].is_null(),
        })
        .collect();
    let Some(space) = space_mut(state, team) else {
        return;
    };
    let mut turns = space.turns.lock().unwrap();
    turns.retain(|id, _| {
        panes
            .iter()
            .any(|pane| on_this_chat(pane, team) && pane.id == *id)
    });
    for pane in panes.iter().filter(|pane| on_this_chat(pane, team)) {
        turns.entry(pane.id.clone()).or_insert_with(|| {
            space.last_turn += 1;
            space.last_turn
        });
    }
    drop(turns);
    space.core.set_panes(panes);
}

fn run_step(hub: &mut Hub<Extra>, state: &mut App, team: &str, step: Step) {
    run_calls(hub, state, team, &step);
    deliver(state, team, step);
}

fn run_calls(hub: &mut Hub<Extra>, state: &mut App, team: &str, step: &Step) -> bool {
    let mut decided = false;
    let chat = format!("slack/{team}");
    for call in &step.calls {
        match call {
            Call::Send { pane, text } => {
                let reply = hub.rpc(
                    "agent.send",
                    json!({"pane": pane, "text": text, "to": chat}),
                );
                drain_calls(hub, state);
                let now = slack::now_secs();
                if reply.get("error").is_some() {
                    let reason = reply["error"]["message"].as_str().unwrap_or("Rejected");
                    if let Some(space) = space_mut(state, team) {
                        let held = space.core.send_result(pane, false, reason, now);
                        deliver(state, team, held);
                    }
                } else if let Some(space) = space_mut(state, team) {
                    let sent = space.core.send_result(pane, true, "", now);
                    deliver(state, team, sent);
                }
            }
            Call::Decide { id, allow } => {
                let reply = hub.rpc(
                    "agent.decide",
                    json!({"id": id, "allow": allow, "to": chat}),
                );
                drain_calls(hub, state);
                decided = reply.get("error").is_none();
            }
        }
    }
    decided
}

fn deliver(state: &mut App, team: &str, step: Step) {
    deliver_turn(state, team, step, None, None);
}

fn deliver_turn(
    state: &mut App,
    team: &str,
    step: Step,
    turn: Option<u64>,
    notice: Option<String>,
) {
    let Some(space) = space_mut(state, team) else {
        return;
    };
    if space.core.paired().is_none() {
        return;
    }
    let notice = |text: &str| notice.clone().unwrap_or_else(|| slack::first_line(text));
    for out in step.out {
        match out {
            Out::Say { text, pane } => {
                let thread = pane
                    .as_ref()
                    .and_then(|id| space.last_from.get(id).cloned());
                enqueue(
                    space,
                    Job {
                        turn,
                        thread,
                        notice: notice(&text),
                        ..text_job(space, &text, pane)
                    },
                );
            }
            Out::Ask { pane, id, text } => {
                let thread = space.last_from.get(&pane).cloned();
                enqueue(
                    space,
                    Job {
                        gen: space.gen.load(Ordering::SeqCst),
                        team: space.id.clone(),
                        token: space.token.clone(),
                        channel: space.channel.clone(),
                        notice: notice(&text),
                        text,
                        pane: Some(pane),
                        ask: Some(id),
                        ts: String::new(),
                        thread,
                        kind: SendKind::Ask,
                        turn,
                    },
                );
            }
            Out::Close { text, .. } => {
                if !text.is_empty() {
                    enqueue(space, text_job(space, &text, None));
                }
            }
        }
    }
}

fn text_job(space: &Space, text: &str, pane: Option<String>) -> Job {
    Job {
        gen: space.gen.load(Ordering::SeqCst),
        team: space.id.clone(),
        token: space.token.clone(),
        channel: space.channel.clone(),
        text: text.to_string(),
        notice: slack::first_line(text),
        pane,
        ask: None,
        ts: String::new(),
        thread: None,
        kind: SendKind::Text,
        turn: None,
    }
}

fn enqueue(space: &mut Space, job: Job) {
    if job.token.is_empty() || job.channel.is_empty() {
        return;
    }
    if space.queued >= 200 && !matches!(job.kind, SendKind::Edit) {
        return;
    }
    space.queued += 1;
    let _ = space.send_tx.send(job);
}

fn on_sent(
    state: &mut App,
    team: &str,
    gen: u64,
    pane: Option<String>,
    thread: Option<String>,
    result: Result<String, CallError>,
) {
    let Some(space) = space_mut(state, team) else {
        return;
    };
    if space.gen.load(Ordering::SeqCst) != gen {
        return;
    }
    space.queued = space.queued.saturating_sub(1);
    match result {
        Ok(ts) => {
            if space.up {
                space.error.clear();
            }
            if let (Some(pane), false) = (pane, ts.is_empty()) {
                know_thread(space, thread.as_ref().unwrap_or(&ts), pane);
            }
            save_space(space);
        }
        Err(error) => space.error = slack::refused(error),
    }
}

fn start_sender(tx: Sender<Wire>, current: Arc<AtomicU64>, turns: Turns) -> Sender<Job> {
    let (job_tx, job_rx) = mpsc::channel::<Job>();
    std::thread::spawn(move || {
        let mut backoff = 1u64;
        let mut last = Instant::now() - Duration::from_secs(1);
        while let Ok(job) = job_rx.recv() {
            loop {
                let off = job.turn.is_some()
                    && job.turn
                        != job
                            .pane
                            .as_ref()
                            .and_then(|pane| turns.lock().unwrap().get(pane).copied());
                if off || current.load(Ordering::SeqCst) != job.gen {
                    let _ = tx.send(HubMsg::Extra(Extra::Sent {
                        team: job.team.clone(),
                        gen: job.gen,
                        pane: None,
                        thread: None,
                        result: Ok(String::new()),
                    }));
                    break;
                }
                if matches!(job.kind, SendKind::Text | SendKind::Ask) {
                    let wait = Duration::from_secs(1).saturating_sub(last.elapsed());
                    if !wait.is_zero() {
                        std::thread::sleep(wait);
                    }
                }
                let result = match job.kind {
                    SendKind::Text => slack::post(
                        &job.token,
                        &job.channel,
                        &job.text,
                        &job.notice,
                        job.thread.as_deref(),
                        None,
                    ),
                    SendKind::Ask => slack::post(
                        &job.token,
                        &job.channel,
                        &job.text,
                        &job.notice,
                        job.thread.as_deref(),
                        job.ask.as_deref(),
                    ),
                    SendKind::Edit => slack::update(&job.token, &job.channel, &job.ts, &job.text)
                        .map(|_| job.ts.clone()),
                };
                match result {
                    Ok(id) => {
                        backoff = 1;
                        last = Instant::now();
                        let _ = tx.send(HubMsg::Extra(Extra::Sent {
                            team: job.team.clone(),
                            gen: job.gen,
                            pane: job.pane.clone(),
                            thread: job.thread.clone(),
                            result: Ok(id),
                        }));
                        break;
                    }
                    Err(CallError::Api(message)) => {
                        let _ = tx.send(HubMsg::Extra(Extra::Sent {
                            team: job.team.clone(),
                            gen: job.gen,
                            pane: job.pane.clone(),
                            thread: job.thread.clone(),
                            result: Err(CallError::Api(message)),
                        }));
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
