//! Task board extension. Reads and writes `{state}/tasks.json`.

use std::env;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::io::{FromRawFd, RawFd};
use std::path::PathBuf;

use serde_json::{json, Value};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Task {
    id: String,
    title: String,
    pane: Option<String>,
    column: String,
}

struct Board {
    path: PathBuf,
    tasks: Vec<Task>,
}

impl Board {
    fn open() -> Self {
        let path = state_dir().join("tasks.json");
        let tasks = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { path, tasks }
    }

    fn handle(&mut self, method: &str, params: &Value) -> Result<Value, &'static str> {
        match method {
            "task.list" => Ok(json!(self.tasks.iter().map(task_json).collect::<Vec<_>>())),
            "task.create" => self.create(params),
            "task.move" => self.move_task(params),
            _ => Err("Rejected"),
        }
    }

    fn create(&mut self, params: &Value) -> Result<Value, &'static str> {
        let title = params
            .get("title")
            .and_then(|title| title.as_str())
            .unwrap_or("")
            .trim();
        if title.is_empty() {
            return Err("Rejected");
        }
        let pane = params
            .get("pane")
            .and_then(|pane| pane.as_str())
            .filter(|pane| !pane.is_empty())
            .map(str::to_string);
        let task = Task {
            id: format!("t{}", self.next_id()),
            title: title.to_string(),
            pane,
            column: "open".to_string(),
        };
        let body = task_json(&task);
        self.tasks.push(task);
        self.save();
        Ok(body)
    }

    fn move_task(&mut self, params: &Value) -> Result<Value, &'static str> {
        let id = params.get("id").and_then(|id| id.as_str()).unwrap_or("");
        let column = params
            .get("column")
            .and_then(|column| column.as_str())
            .unwrap_or("");
        if column != "open" && column != "done" {
            return Err("Rejected");
        }
        let body = {
            let Some(task) = self.tasks.iter_mut().find(|task| task.id == id) else {
                return Err("Rejected");
            };
            task.column = column.to_string();
            task_json(task)
        };
        self.save();
        Ok(body)
    }

    fn next_id(&self) -> u64 {
        self.tasks
            .iter()
            .filter_map(|task| task.id.strip_prefix('t')?.parse::<u64>().ok())
            .max()
            .unwrap_or(0)
            + 1
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_string(&self.tasks) {
            let _ = fs::write(&self.path, text);
        }
    }
}

fn task_json(task: &Task) -> Value {
    json!({
        "id": task.id,
        "title": task.title,
        "pane": task.pane,
        "column": task.column,
    })
}

fn state_dir() -> PathBuf {
    env::current_dir()
        .ok()
        .and_then(|dir| dir.parent()?.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn main() {
    let fd: RawFd = env::var("PTYRA_EXTENSION_FD")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    let file = unsafe { File::from_raw_fd(fd) };
    let mut writer = file.try_clone().expect("fd 3");
    let mut reader = BufReader::new(file);
    rpc(
        &mut writer,
        &mut reader,
        1,
        "extension.register",
        json!({"name":"tasks","methods":["task.create","task.list","task.move"]}),
    );
    let mut board = Board::open();
    let mut line = String::new();
    while reader
        .read_line(&mut line)
        .ok()
        .filter(|n| *n > 0)
        .is_some()
    {
        let value: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
        line.clear();
        let Some(call) = value.get("extension_call") else {
            continue;
        };
        let id = call.get("id").cloned().unwrap_or(Value::Null);
        let method = call.get("method").and_then(Value::as_str).unwrap_or("");
        let params = call.get("params").cloned().unwrap_or(json!({}));
        let reply = match board.handle(method, &params) {
            Ok(result) => json!({"extension_reply":{"id": id, "result": result}}),
            Err(message) => json!({"extension_reply":{"id": id, "error": message}}),
        };
        let _ = writeln!(writer, "{reply}");
        let _ = writer.flush();
    }
}

fn rpc(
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
    }
}
