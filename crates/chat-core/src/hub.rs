//! The fd 3 bus: register, rpc, and view calls.

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::io::{FromRawFd, RawFd};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

pub enum HubMsg<X> {
    Line(Value),
    Gone,
    Extra(X),
}

pub struct Hub<X = ()> {
    writer: File,
    inbox: Receiver<HubMsg<X>>,
    pending: VecDeque<HubMsg<X>>,
    calls: VecDeque<Value>,
    next: u64,
}

impl<X: Send + 'static> Hub<X> {
    pub fn open() -> (Self, Sender<HubMsg<X>>) {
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
                        let _ = reader_tx.send(HubMsg::Gone);
                        break;
                    }
                    Ok(_) => {
                        let value: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
                        let _ = reader_tx.send(HubMsg::Line(value));
                    }
                }
            }
        });
        (
            Self {
                writer,
                inbox,
                pending: VecDeque::new(),
                calls: VecDeque::new(),
                next: 1,
            },
            tx,
        )
    }

    pub fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        let request = json!({"jsonrpc":"2.0","id": id, "method": method, "params": params});
        let _ = writeln!(self.writer, "{request}");
        let _ = self.writer.flush();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(8) {
            match self.inbox.recv_timeout(Duration::from_millis(50)) {
                Ok(HubMsg::Gone) => std::process::exit(0),
                Ok(HubMsg::Line(value)) if value.get("extension_call").is_some() => {
                    self.calls.push_back(value);
                }
                Ok(HubMsg::Line(value)) => {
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

    pub fn take_calls(&mut self) -> Vec<Value> {
        self.calls.drain(..).collect()
    }

    pub fn reply(&mut self, reply: &Value) {
        let _ = writeln!(self.writer, "{reply}");
        let _ = self.writer.flush();
    }

    pub fn pop_pending(&mut self) -> Option<HubMsg<X>> {
        self.pending.pop_front()
    }

    pub fn recv_timeout(&self, limit: Duration) -> Result<HubMsg<X>, RecvTimeoutError> {
        self.inbox.recv_timeout(limit)
    }

    pub fn recv(&self) -> Result<HubMsg<X>, std::sync::mpsc::RecvError> {
        self.inbox.recv()
    }

    pub fn try_recv(&self) -> Result<HubMsg<X>, std::sync::mpsc::TryRecvError> {
        self.inbox.try_recv()
    }
}
