//! Minimal service extension: `hello.greet` and one pane label.

use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::io::{FromRawFd, RawFd};

use serde_json::{json, Value};

fn main() {
    let fd: RawFd = env::var("PTYRA_EXTENSION_FD")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    let file = unsafe { File::from_raw_fd(fd) };
    let mut writer = file.try_clone().expect("fd 3");
    let mut reader = BufReader::new(file);
    if env::var("HELLO_CRASH").ok().as_deref() == Some("1") {
        eprintln!("hello crash");
        std::process::exit(1);
    }
    rpc(
        &mut writer,
        &mut reader,
        1,
        "extension.register",
        json!({"name":"hello","methods":["hello.greet"]}),
    );
    let pane = first_pane(&mut writer, &mut reader);
    if let Some(pane) = pane {
        rpc(
            &mut writer,
            &mut reader,
            2,
            "extension.label",
            json!({"pane": pane, "text": "hello", "url": "https://ptyra.com"}),
        );
    }
    if env::var("HELLO_HANG").ok().as_deref() == Some("1") {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }
    let mut line = String::new();
    while reader.read_line(&mut line).ok().filter(|n| *n > 0).is_some() {
        let value: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
        line.clear();
        if let Some(call) = value.get("extension_call") {
            let id = call.get("id").cloned().unwrap_or(Value::Null);
            let method = call.get("method").and_then(Value::as_str).unwrap_or("");
            let params = call.get("params").cloned().unwrap_or(json!({}));
            let reply = if method == "hello.greet" {
                if env::var("HELLO_SLOW").ok().as_deref() == Some("1") {
                    std::thread::sleep(std::time::Duration::from_secs(6));
                }
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("world");
                json!({"extension_reply":{"id": id, "result": {"text": format!("hello, {name}")}}})
            } else {
                json!({"extension_reply":{"id": id, "error": "Rejected"}})
            };
            let _ = writeln!(writer, "{reply}");
            let _ = writer.flush();
            continue;
        }
    }
}

fn first_pane(writer: &mut File, reader: &mut BufReader<File>) -> Option<String> {
    let listed = rpc(writer, reader, 3, "pane.list", json!({}));
    listed
        .get("result")
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
        .and_then(|row| row.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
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
        if reader.read_line(&mut line).ok().filter(|n| *n > 0).is_none() {
            return Value::Null;
        }
        let value: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
        if value.get("id") == Some(&json!(id)) {
            return value;
        }
    }
}
