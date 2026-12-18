use super::{clip, Rpc};
use serde_json::{json, Value};
use std::io;

pub fn key(name: &str) -> char {
    match name.to_ascii_lowercase().as_bytes() {
        [b'c', b't', b'r', b'l', b'-', c @ (b'a'..=b'z' | b']' | b'\\' | b'^' | b'_')] => {
            (c & 31) as char
        }
        _ => '\x1d',
    }
}

#[derive(Default)]
pub struct Panel {
    pub open: bool,
    fresh: bool,
    page: Value,
    query: String,
    editing: bool,
    hits: Vec<Value>,
    index: usize,
    choices: Vec<Value>,
    ask_page: usize,
    pub answered: Option<Value>,
    error: Option<String>,
}

impl Panel {
    fn toggle(&mut self) -> bool {
        let literal = self.open && self.fresh;
        *self = Self {
            open: !self.open,
            fresh: !self.open,
            ..Self::default()
        };
        literal
    }

    pub fn close(&mut self, rpc: &mut Rpc, client: &str) -> io::Result<()> {
        *self = Self::default();
        rpc.call(
            "view.scroll",
            &json!({"client":client,"offset":0}).to_string(),
        )?;
        Ok(())
    }

    pub fn resize(&mut self, rpc: &mut Rpc, client: &str, rows: u16) -> io::Result<()> {
        let reply = rpc.call(
            "view.scroll",
            &json!({"client":client,"rows":rows}).to_string(),
        )?;
        self.page = serde_json::from_str::<Value>(&reply)?["result"].take();
        Ok(())
    }

    pub fn input(
        &mut self,
        rpc: &mut Rpc,
        client: &str,
        event: &Value,
        reserved: char,
        rows: u16,
    ) -> io::Result<()> {
        let Some(mut keys) = event["keys"].as_str() else {
            if !self.open {
                rpc.call("view.input", &event.to_string())?;
            }
            self.fresh = false;
            return Ok(());
        };
        while !keys.is_empty() {
            if !self.open && !keys.starts_with(reserved) {
                let end = keys.find(reserved).unwrap_or(keys.len());
                rpc.call("view.input", &json!({"keys":&keys[..end]}).to_string())?;
                keys = &keys[end..];
                continue;
            }
            self.error = None;
            let ch = keys.chars().next().unwrap();
            let mut params = json!({"client":client,"rows":rows});
            let mut method = "view.scroll";
            if ch == reserved
                || ch == '\x1b' && !keys.starts_with("\x1b[") && !keys.starts_with("\x1bO")
            {
                keys = &keys[ch.len_utf8()..];
                let literal = self.toggle() && ch == reserved;
                if !self.open {
                    self.close(rpc, client)?;
                    if literal {
                        rpc.call("view.input", &json!({"keys":reserved}).to_string())?;
                    }
                    continue;
                }
            } else {
                self.fresh = false;
                let len = if ch == '\x1b' {
                    keys[2..]
                        .find(|c: char| ('@'..='~').contains(&c))
                        .map_or(keys.len(), |n| n + 3)
                } else {
                    ch.len_utf8()
                };
                let token = &keys[..len];
                keys = &keys[len..];
                if self.editing {
                    match ch {
                        '\r' | '\n' => {
                            self.editing = false;
                            let result = rpc.call(
                                "view.search",
                                &json!({"client":client,"query":self.query}).to_string(),
                            )?;
                            let mut reply: Value = serde_json::from_str(&result)?;
                            self.hits = reply["result"]["hits"]
                                .as_array_mut()
                                .map(std::mem::take)
                                .unwrap_or_default();
                            self.index = 0;
                        }
                        '\x7f' | '\x08' => {
                            self.query.pop();
                            continue;
                        }
                        _ => {
                            if !ch.is_control() {
                                self.query.push(ch)
                            }
                            continue;
                        }
                    }
                } else {
                    match token {
                        "/" => {
                            self.editing = true;
                            self.query.clear();
                            self.hits.clear();
                            continue;
                        }
                        "n" | "N" if !self.hits.is_empty() => {
                            let count = self.hits.len();
                            self.index =
                                (self.index + if token == "n" { 1 } else { count - 1 }) % count;
                        }
                        "[" | "]" => {
                            method = "view.jump";
                            params["to"] = json!(if token == "[" { "previous" } else { "next" });
                        }
                        "g" | "\x1b[H" | "\x1bOH" | "\x1b[1~" | "\x1b[7~" => {
                            params["line"] = json!(0)
                        }
                        "G" | "\x1b[F" | "\x1bOF" | "\x1b[4~" | "\x1b[8~" => {
                            params["line"] = json!(u64::MAX)
                        }
                        "\x1b[5~" => params["delta"] = json!(-i64::from(rows)),
                        "\x1b[6~" => params["delta"] = json!(rows),
                        "\x1b[A" | "\x1bOA" => params["delta"] = json!(-1),
                        "\x1b[B" | "\x1bOB" => params["delta"] = json!(1),
                        "\t" => {
                            self.ask_page += 1;
                            continue;
                        }
                        _ => {
                            if let Some(choice) = ch
                                .to_digit(10)
                                .and_then(|n| n.checked_sub(1))
                                .and_then(|i| self.choices.get(i as usize))
                            {
                                let reply: Value = serde_json::from_str(
                                    &rpc.call("view.answer", &choice.to_string())?,
                                )?;
                                if let Some(message) = reply["error"]["message"].as_str() {
                                    self.error = Some(message.to_string());
                                } else {
                                    self.answered = Some(choice["id"].clone());
                                    self.choices.clear();
                                }
                            }
                            continue;
                        }
                    }
                }
                if matches!(token, "n" | "N" | "\r" | "\n") {
                    let Some(hit) = self.hits.get(self.index) else {
                        continue;
                    };
                    if hit["line"].is_null() {
                        continue;
                    }
                    params["line"] = hit["line"].clone();
                }
            }
            let reply = rpc.call(method, &params.to_string())?;
            self.page = serde_json::from_str::<Value>(&reply)?["result"].take();
        }
        Ok(())
    }

    pub fn render(
        &mut self,
        asks: &[Value],
        rows: u16,
        cols: u16,
        slots: u16,
    ) -> (String, Vec<String>, String) {
        let mut lines = vec![String::new(); usize::from(rows)];
        for (dest, line) in lines
            .iter_mut()
            .zip(self.page["lines"].as_array().into_iter().flatten())
        {
            *dest = clip(line.as_str().unwrap_or_default(), cols, false);
        }
        let mut status = "Panel Esc close PgUp/Dn g/G [] prompts / find n/N".to_owned();
        if self.editing {
            status = format!("Panel /{}_", self.query);
        } else if let Some(hit) = self.hits.get(self.index) {
            status = format!(
                "Panel {}/{} n/N / find Esc close",
                self.index + 1,
                self.hits.len()
            );
            if let Some(command) = hit["text"].as_str() {
                lines[0] = clip(command, cols, false);
            }
            for line in &mut lines {
                *line = line.replace(&self.query, &format!("\x1b[7m{}\x1b[0m", self.query));
            }
        } else if !self.query.is_empty() {
            status = "Panel no matches / find Esc close".into();
        }
        let mut entries = Vec::new();
        for ask in asks {
            let prompt = ask["prompt"].as_str().unwrap_or_default();
            let choices = ask["choices"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if choices.is_empty() {
                entries.push((format!("Info {prompt}"), None));
            }
            for label in choices {
                entries.push((
                    format!("{}  {prompt}", label.as_str().unwrap_or_default()),
                    Some(json!({"id":ask["id"],"choice":label})),
                ));
            }
        }
        self.choices.clear();
        let mut history = Vec::new();
        if !entries.is_empty() {
            let size = usize::from(slots).clamp(1, 9);
            let pages = entries.len().div_ceil(size);
            self.ask_page %= pages;
            if !self.editing {
                status = format!(
                    "Panel 1-9 answer Tab asks {}/{} Esc close / find",
                    self.ask_page + 1,
                    pages
                );
            }
            for (mut text, choice) in entries.into_iter().skip(self.ask_page * size).take(size) {
                if let Some(choice) = choice {
                    self.choices.push(choice);
                    text = format!("{} {text}", self.choices.len());
                }
                history.push(text);
            }
            if slots == 0 {
                lines[0] = clip(&history[0], cols, false);
            }
        }
        if let Some(error) = &self.error {
            status = format!("Panel {error} Esc close");
        }
        (lines.join("\n"), history, status)
    }
}

#[test]
fn view_key() {
    assert_eq!(key("ctrl-g"), '\x07');
    assert_eq!(key("Ctrl-]"), '\x1d');
    assert_eq!(key("ctrl-gg"), '\x1d');
    let mut panel = Panel::default();
    assert!(!panel.toggle());
    assert!(panel.open);
    assert!(panel.toggle());
    assert!(!panel.open);
}

#[test]
fn panel_swallows_keys_and_paste() {
    use std::{
        io::{BufReader, Read, Write},
        os::unix::net::UnixStream,
    };
    let (stream, mut server) = UnixStream::pair().unwrap();
    let mut rpc = Rpc {
        view: Some(("v1".into(), "test".into())),
        read: BufReader::new(stream.try_clone().unwrap()),
        write: stream,
    };
    server.write_all(b"{}\n{}\n{}\n{}\n{}\n").unwrap();
    let mut panel = Panel::default();
    for event in [
        json!({"keys":"\u{7}xyz"}),
        json!({"paste":"discard"}),
        json!({"keys":"\u{7}\u{7}\u{7}"}),
    ] {
        panel
            .input(&mut rpc, "a", &event, key("ctrl-g"), 10)
            .unwrap();
    }
    drop(rpc);
    let mut sent = String::new();
    server.read_to_string(&mut sent).unwrap();
    let writes: Vec<Value> = sent
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .filter(|v| v["method"] == "view.input")
        .collect();
    assert_eq!(writes.len(), 1);
    assert_eq!(
        writes[0]["params"],
        json!({"client":"v1","token":"test","keys":"\u{7}"})
    );
}
