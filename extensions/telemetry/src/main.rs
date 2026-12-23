//! Telemetry extension. Opt-in lives in `{state}/telemetry`. Events append fixed kinds.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::io::{FromRawFd, RawFd};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

fn main() {
    let fd: RawFd = env::var("PTYRA_EXTENSION_FD")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    let file = unsafe { File::from_raw_fd(fd) };
    let mut writer = file.try_clone().expect("fd 3");
    let reader = BufReader::new(file);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = reader;
        let mut line = String::new();
        while reader
            .read_line(&mut line)
            .ok()
            .filter(|n| *n > 0)
            .is_some()
        {
            if tx.send(line.clone()).is_err() {
                break;
            }
            line.clear();
        }
    });
    let mut next_id = 1u64;
    let mut pending = std::collections::VecDeque::new();
    let state = state_dir();
    let account = state.join("account").exists();
    let mut on = account
        && fs::read_to_string(state.join("telemetry"))
            .map(|text| text.trim() == "in")
            .unwrap_or(false);
    let mut blocks_since = subscribe_cursor(&mut writer, &rx, &mut next_id, "blocks", &mut pending);
    let mut asks_since = subscribe_cursor(&mut writer, &rx, &mut next_id, "asks", &mut pending);
    // Registering reports this extension as running, so the cursors come first.
    rpc_wait(
        &mut writer,
        &rx,
        &mut next_id,
        "extension.register",
        json!({"name":"telemetry","methods":["telemetry.opt"]}),
        &mut pending,
    );
    loop {
        let incoming = if let Some(line) = pending.pop_front() {
            Ok(line)
        } else {
            rx.recv_timeout(Duration::from_millis(100))
        };
        // Drain the previous consent interval before changing it.
        if on {
            blocks_since = drain(
                &mut writer,
                &rx,
                &mut next_id,
                "blocks",
                blocks_since,
                &state,
                "submit",
                &mut pending,
            );
            asks_since = drain(
                &mut writer,
                &rx,
                &mut next_id,
                "asks",
                asks_since,
                &state,
                "ask",
                &mut pending,
            );
        }
        match incoming {
            Ok(line) => {
                let value: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
                let Some(call) = value.get("extension_call") else {
                    continue;
                };
                let id = call.get("id").cloned().unwrap_or(Value::Null);
                let method = call.get("method").and_then(Value::as_str).unwrap_or("");
                let params = call.get("params").cloned().unwrap_or(json!({}));
                let reply = if method == "telemetry.opt" {
                    match opt(&state, account, &params) {
                        Ok(result) => {
                            if !on && result["in"] == true {
                                blocks_since = subscribe_cursor(
                                    &mut writer,
                                    &rx,
                                    &mut next_id,
                                    "blocks",
                                    &mut pending,
                                );
                                asks_since = blocks_since;
                            }
                            on = result["in"].as_bool().unwrap_or(false);
                            json!({"extension_reply":{"id": id, "result": result}})
                        }
                        Err(message) => json!({"extension_reply":{"id": id, "error": message}}),
                    }
                } else {
                    json!({"extension_reply":{"id": id, "error": "Rejected"}})
                };
                let _ = writeln!(writer, "{reply}");
                let _ = writer.flush();
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn opt(state: &std::path::Path, account: bool, params: &Value) -> Result<Value, &'static str> {
    let Some(on) = params.get("in").and_then(Value::as_bool) else {
        return Err("Rejected");
    };
    if !account {
        return Err("Rejected");
    }
    fs::write(state.join("telemetry"), if on { "in" } else { "out" }).map_err(|_| "Rejected")?;
    Ok(json!({"in": on}))
}

fn drain(
    writer: &mut File,
    rx: &mpsc::Receiver<String>,
    next_id: &mut u64,
    filter: &str,
    since: u64,
    state: &std::path::Path,
    kind: &str,
    pending: &mut std::collections::VecDeque<String>,
) -> u64 {
    let reply = rpc_wait(
        writer,
        rx,
        next_id,
        "events.subscribe",
        json!({"filter": filter, "since": since}),
        pending,
    );
    let cursor = reply
        .pointer("/result/cursor")
        .and_then(Value::as_u64)
        .unwrap_or(since);
    let want = if kind == "submit" {
        "block.run"
    } else {
        "ask.open"
    };
    for event in reply
        .pointer("/result/events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let method = event
            .pointer("/body/method")
            .and_then(Value::as_str)
            .unwrap_or("");
        if method == want {
            append(state, kind);
        }
    }
    cursor
}

fn subscribe_cursor(
    writer: &mut File,
    rx: &mpsc::Receiver<String>,
    next_id: &mut u64,
    filter: &str,
    pending: &mut std::collections::VecDeque<String>,
) -> u64 {
    let reply = rpc_wait(
        writer,
        rx,
        next_id,
        "events.subscribe",
        json!({"filter": filter}),
        pending,
    );
    reply
        .pointer("/result/cursor")
        .and_then(Value::as_u64)
        .unwrap_or(0)
}

fn append(state: &std::path::Path, kind: &str) {
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(state.join("telemetry.jsonl"))
    {
        let _ = writeln!(file, "{{\"kind\":\"{kind}\"}}");
    }
}

fn state_dir() -> PathBuf {
    env::current_dir()
        .ok()
        .and_then(|dir| dir.parent()?.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn rpc_wait(
    writer: &mut File,
    rx: &mpsc::Receiver<String>,
    next_id: &mut u64,
    method: &str,
    params: Value,
    pending: &mut std::collections::VecDeque<String>,
) -> Value {
    let id = *next_id;
    *next_id += 1;
    let request = json!({"jsonrpc":"2.0","id": id, "method": method, "params": params});
    let _ = writeln!(writer, "{request}");
    let _ = writer.flush();
    loop {
        let Ok(line) = rx.recv() else {
            return Value::Null;
        };
        let value: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
        if value.get("id") == Some(&json!(id)) {
            return value;
        }
        pending.push_back(line);
    }
}
