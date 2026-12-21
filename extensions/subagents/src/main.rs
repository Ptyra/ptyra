//! Subagent sidebar extension. Names live here and drop when the occupant exits.

use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::io::{FromRawFd, RawFd};

use serde_json::{json, Value};

struct Row {
    occupant: String,
    name: String,
    state: String,
}

fn main() {
    let fd: RawFd = env::var("PTYRA_EXTENSION_FD")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    let file = unsafe { File::from_raw_fd(fd) };
    let mut writer = file.try_clone().expect("fd 3");
    let mut reader = BufReader::new(file);
    let mut pending = std::collections::VecDeque::new();
    rpc(
        &mut pending,
        &mut writer,
        &mut reader,
        1,
        "extension.register",
        json!({"name":"subagents","methods":["subagent.register","subagent.report","subagent.list"]}),
    );
    let mut rows: Vec<Row> = Vec::new();
    let mut next_id = 2u64;
    loop {
        let value = if let Some(call) = pending.pop_front() {
            call
        } else {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            serde_json::from_str(line.trim()).unwrap_or(Value::Null)
        };
        let Some(call) = value.get("extension_call") else {
            continue;
        };
        let id = call.get("id").cloned().unwrap_or(Value::Null);
        let method = call.get("method").and_then(Value::as_str).unwrap_or("");
        let params = call.get("params").cloned().unwrap_or(json!({}));
        let reply = rpc(
            &mut pending,
            &mut writer,
            &mut reader,
            next_id,
            "events.subscribe",
            json!({"filter":"occupants"}),
        );
        next_id += 1;
        let live = reply.pointer("/result/snapshot").and_then(Value::as_array);
        let is_live =
            |name: &str| live.is_some_and(|items| items.iter().any(|row| row["name"] == name));
        if live.is_some() {
            rows.retain(|row| is_live(&row.occupant));
        }
        let reply = match handle(method, &params, &mut rows, is_live) {
            Ok(result) => json!({"extension_reply":{"id": id, "result": result}}),
            Err(message) => json!({"extension_reply":{"id": id, "error": message}}),
        };
        let _ = writeln!(writer, "{reply}");
        let _ = writer.flush();
    }
}

fn handle(
    method: &str,
    params: &Value,
    rows: &mut Vec<Row>,
    is_live: impl Fn(&str) -> bool,
) -> Result<Value, &'static str> {
    match method {
        "subagent.register" => {
            let occupant = params.get("occupant").and_then(Value::as_str).unwrap_or("");
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            if !valid_name(name) || !is_live(occupant) {
                return Err("Rejected");
            }
            if rows
                .iter()
                .any(|row| row.occupant == occupant && row.name == name)
            {
                return Err("Rejected");
            }
            rows.push(Row {
                occupant: occupant.to_string(),
                name: name.to_string(),
                state: "unknown".into(),
            });
            Ok(json!({"name": name, "occupant": occupant, "state": "unknown"}))
        }
        "subagent.report" => {
            let occupant = params.get("occupant").and_then(Value::as_str).unwrap_or("");
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let state = match params.get("state").and_then(Value::as_str).unwrap_or("") {
                "working" | "idle" | "done" => params.get("state").and_then(Value::as_str).unwrap(),
                _ => "unknown",
            };
            let Some(row) = rows
                .iter_mut()
                .find(|row| row.occupant == occupant && row.name == name)
            else {
                return Err("Rejected");
            };
            row.state = state.to_string();
            Ok(json!({"name": name, "occupant": occupant, "state": row.state}))
        }
        "subagent.list" => Ok(json!(rows
            .iter()
            .map(|row| json!({"name": row.name, "occupant": row.occupant, "state": row.state}))
            .collect::<Vec<_>>())),
        _ => Err("Rejected"),
    }
}

fn valid_name(name: &str) -> bool {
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

fn rpc(
    pending: &mut std::collections::VecDeque<Value>,
    writer: &mut File,
    reader: &mut BufReader<File>,
    id: u64,
    method: &str,
    params: Value,
) -> Value {
    let request = json!({"jsonrpc":"2.0","id": id, "method": method, "params": params});
    let _ = writeln!(writer, "{request}");
    let _ = writer.flush();
    let mut line = String::new();
    loop {
        line.clear();
        if reader
            .read_line(&mut line)
            .ok()
            .filter(|n| *n > 0)
            .is_none()
        {
            return Value::Null;
        }
        let value: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
        if value.get("id") == Some(&json!(id)) {
            return value;
        }
        pending.push_back(value);
    }
}
