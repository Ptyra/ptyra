//! Tasks stored by the server. A task can name a pane. The screen does not create one.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Task {
    id: String,
    title: String,
    pane: Option<String>,
    column: String,
}

pub struct Board {
    path: PathBuf,
    tasks: Vec<Task>,
}

impl Board {
    pub fn open(root: &Path) -> Self {
        let path = root.join("tasks.json");
        let tasks = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { path, tasks }
    }

    pub fn handle(&mut self, line: &str) -> Option<String> {
        let value: Value = serde_json::from_str(line).ok()?;
        let method = value.get("method").and_then(|method| method.as_str())?;
        if !method.starts_with("task.") {
            return None;
        }
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        let params = value.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "task.list" => Ok(json!(self.tasks.iter().map(task_json).collect::<Vec<_>>())),
            "task.create" => self.create(&params),
            "task.move" => self.move_task(&params),
            _ => Err("Rejected"),
        };
        Some(match result {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}).to_string(),
            Err(message) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32000, "message": message}
            })
            .to_string(),
        })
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
