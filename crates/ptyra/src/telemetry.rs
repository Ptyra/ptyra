//! Product events for an account that opted in. The log is a fixed set of kinds.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

pub struct Telemetry {
    flag: PathBuf,
    events: PathBuf,
    on: bool,
    account: bool,
}

impl Telemetry {
    pub fn open(root: &Path, account: bool) -> Self {
        let flag = root.join("telemetry");
        let on = account
            && fs::read_to_string(&flag)
                .map(|text| text.trim() == "in")
                .unwrap_or(false);
        Self {
            flag,
            events: root.join("telemetry.jsonl"),
            on,
            account,
        }
    }

    pub fn opt_line(&mut self, line: &str) -> Option<String> {
        let value: Value = serde_json::from_str(line).ok()?;
        if value.get("method").and_then(|method| method.as_str()) != Some("telemetry.opt") {
            return None;
        }
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        let Some(on) = value
            .get("params")
            .and_then(|params| params.get("in"))
            .and_then(|on| on.as_bool())
        else {
            return Some(rejected(&id));
        };
        if !self.account {
            return Some(rejected(&id));
        }
        self.on = on;
        let _ = fs::write(&self.flag, if on { "in" } else { "out" });
        Some(json!({"jsonrpc":"2.0","id":id,"result":{"in":on}}).to_string())
    }

    pub fn note(&mut self, line: &str, response: &str) {
        if !self.on || !response.contains("\"result\"") {
            return;
        }
        let kind = match method_of(line).as_deref() {
            Some("block.run") => "submit",
            Some("ask.open") => "ask",
            _ => return,
        };
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.events)
        {
            let _ = writeln!(file, "{{\"kind\":\"{kind}\"}}");
        }
    }
}

fn method_of(line: &str) -> Option<String> {
    let value: Value = serde_json::from_str(line).ok()?;
    value
        .get("method")
        .and_then(|method| method.as_str())
        .map(str::to_string)
}

fn rejected(id: &Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": -32000, "message": "Rejected"}
    })
    .to_string()
}
