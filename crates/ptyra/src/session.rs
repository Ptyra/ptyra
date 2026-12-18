//! One pane's commands. Submit and `block.run` are the same write.

use serde_json::{json, Value};

use crate::agents::{Agents, OccupantInfo, Reject};
use crate::blocks::{Block, Machine};

/// Submit refused to write.
#[derive(Debug, PartialEq, Eq)]
pub struct Busy;

/// In-memory pane used by Submit and the JSON-RPC methods.
pub struct Session {
    machine: Machine,
    pending: String,
    agents: Agents,
    written: Vec<u8>,
    screen: String,
    rows: u16,
    cols: u16,
    focus_moves: u32,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self {
            machine: Machine::new(),
            pending: String::new(),
            agents: Agents::new(),
            written: Vec::new(),
            screen: String::new(),
            rows: 24,
            cols: 80,
            focus_moves: 0,
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.machine.feed(bytes);
    }

    pub fn blocks(&self) -> &[Block] {
        self.machine.blocks()
    }

    pub fn written(&self) -> &[u8] {
        &self.written
    }

    pub fn size(&self) -> (u16, u16) {
        (self.rows, self.cols)
    }

    pub fn focus_moves(&self) -> u32 {
        self.focus_moves
    }

    pub fn push_pending(&mut self, text: &str) {
        self.pending.push_str(text);
    }

    pub fn open_ask(&mut self) {
        self.agents.open_ask(None);
    }

    pub fn open_ask_for(&mut self, occupant: &str) {
        self.agents.open_ask(Some(occupant));
    }

    pub fn ask_is_open(&self) -> bool {
        self.agents.ask_is_open()
    }

    pub fn answer(&mut self, choice: &str, _client: &str) -> Result<(), Reject> {
        self.agents.answer(choice)
    }

    pub fn answer_of(&self) -> Option<&str> {
        self.agents.answer_of()
    }

    pub fn start_occupant(&mut self, name: &str, command: &str) -> Result<(), Reject> {
        self.agents.start(name, command)
    }

    pub fn wait_exit(&mut self, name: &str) {
        self.agents.wait_exit(name);
    }

    pub fn reap(&mut self) {
        self.agents.reap();
    }

    pub fn occupant(&self, name: &str) -> Option<OccupantInfo> {
        self.agents.occupant(name)
    }

    pub fn report_state(&mut self, name: &str, state: &str) -> Result<(), Reject> {
        self.agents.report(name, state)
    }

    pub fn show_on_screen(&mut self, text: &str) {
        self.screen.push_str(text);
    }

    pub fn arm_wait(&mut self, block_id: &str) {
        self.agents.arm_wait(block_id);
    }

    pub fn ack_block(&mut self, block_id: &str) {
        self.agents.ack(block_id);
    }

    pub fn timeout_wait(&mut self, block_id: &str) {
        self.agents.timeout(block_id);
    }

    pub fn wait_state(&mut self, block_id: &str) -> &'static str {
        let finished = self
            .blocks()
            .iter()
            .any(|block| block.id == block_id && block.state == "finished");
        self.agents.wait_state(block_id, finished)
    }

    pub fn click_grid(&mut self) {}

    pub fn key_to_grid(&mut self, _key: &str) {}

    pub fn send_keys(&mut self, keys: &str) -> Result<(), Busy> {
        if self.agents.ask_is_open() {
            return Err(Busy);
        }
        self.written.extend_from_slice(keys.as_bytes());
        Ok(())
    }

    pub fn focus_client(&mut self) {
        self.focus_moves += 1;
    }

    pub fn split(&mut self) {}

    pub fn watch(&mut self, client: &str) {
        self.agents.watch(client);
    }

    pub fn note_failure(&mut self) {
        self.agents.note_failure();
    }

    pub fn look(&mut self, client: &str) {
        self.agents.look(client);
    }

    pub fn badge(&self, client: &str) -> (bool, bool) {
        self.agents.badge(client)
    }

    pub fn submit(&mut self, command: &str) -> Result<(), Busy> {
        if self.agents.ask_is_open() || !self.pending.is_empty() || !self.at_prompt() {
            return Err(Busy);
        }
        if !self.machine.set_command_typed(command) {
            return Err(Busy);
        }
        self.written.extend_from_slice(command.as_bytes());
        self.written.push(b'\n');
        Ok(())
    }

    /// One JSON-RPC 2.0 request. `resize` and `focus` are rejected and change nothing.
    pub fn call(&mut self, request: &str) -> String {
        let value: Value = match serde_json::from_str(request) {
            Ok(value) => value,
            Err(_) => {
                return json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": {"code": -32700, "message": "Parse error"}
                })
                .to_string();
            }
        };
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        let method = value
            .get("method")
            .and_then(|method| method.as_str())
            .unwrap_or("");
        let params = value.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "block.run" => {
                let command = params
                    .get("command")
                    .and_then(|command| command.as_str())
                    .unwrap_or("");
                match self.submit(command) {
                    Ok(()) => Ok(block_value(
                        self.blocks().last().expect("submit opened no block"),
                    )),
                    Err(Busy) => Err("Busy"),
                }
            }
            "block.get" => {
                let id = params.get("id").and_then(|id| id.as_str()).unwrap_or("");
                match self.blocks().iter().find(|block| block.id == id) {
                    Some(block) => Ok(block_value(block)),
                    None => Err("Rejected"),
                }
            }
            "resize" | "focus" => Err("Rejected"),
            _ => Err("Rejected"),
        };
        match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
            Err(message) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32000, "message": message}
            })
            .to_string(),
        }
    }

    fn at_prompt(&self) -> bool {
        self.machine
            .blocks()
            .last()
            .is_some_and(|block| matches!(block.state, "prompt" | "input"))
    }
}

fn block_value(block: &Block) -> Value {
    json!({
        "id": block.id,
        "state": block.state,
        "command_typed": block.command_typed,
        "routed_by": block.routed_by,
        "exit_code": block.exit_code,
        "parent_id": block.parent_id,
    })
}
