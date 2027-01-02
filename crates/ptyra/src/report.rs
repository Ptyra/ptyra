//! Agent reports (M44): `ESC ] 7701 ; token ; name ; state` ended by BEL or ST.
//! Every such sequence is taken out of pane output, whatever its token.

use serde_json::json;

/// Body bytes after `ESC ]` one sequence may hold. A longer one is dropped.
pub const REPORT_CAP: usize = 256;

const PREFIX: &[u8] = b"7701;";

/// Whether typed `keys` can answer an agent's question. Moving through its choices
/// (arrows, Tab, Space) and editing (Backspace) do not. Esc and Ctrl-C do.
pub fn answers(keys: &str) -> bool {
    !keys.starts_with("\x1b[")
        && !keys.starts_with("\x1bO")
        && keys.chars().any(|key| !matches!(key, '\t' | ' ' | '\x7f'))
}

/// Output split around report sequences. Text goes on to the emulator and the log.
pub enum Part {
    Text(Vec<u8>),
    Report(Vec<u8>),
}

#[derive(Default, Clone, Copy)]
enum Scan {
    #[default]
    Ground,
    Esc,
    /// After `ESC ]`, matching `7701;`.
    Osc(usize),
    /// Inside OSC 7701, collecting the body after `7701;`.
    Body,
    /// ESC inside OSC 7701, waiting for `\`.
    BodyEsc,
    /// Another OSC: copy through BEL or ST.
    Other,
    OtherEsc,
}

/// Byte scanner that holds a split sequence across reads.
#[derive(Default)]
pub struct Splitter {
    scan: Scan,
    body: Vec<u8>,
    over: bool,
    held: Vec<u8>,
}

impl Splitter {
    pub fn scan(&mut self, bytes: &[u8]) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut text = Vec::new();
        for &byte in bytes {
            self.step(byte, &mut text, &mut parts);
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        parts
    }

    fn step(&mut self, byte: u8, text: &mut Vec<u8>, parts: &mut Vec<Part>) {
        match self.scan {
            Scan::Ground => {
                if byte == 0x1b {
                    self.held.clear();
                    self.held.push(0x1b);
                    self.scan = Scan::Esc;
                } else {
                    text.push(byte);
                }
            }
            Scan::Esc => {
                if byte == b']' {
                    self.held.push(b']');
                    self.scan = Scan::Osc(0);
                } else if byte == 0x1b {
                    text.push(0x1b);
                    self.held.clear();
                    self.held.push(0x1b);
                } else {
                    text.push(0x1b);
                    text.push(byte);
                    self.held.clear();
                    self.scan = Scan::Ground;
                }
            }
            Scan::Osc(matched) => {
                if matched < PREFIX.len() && byte == PREFIX[matched] {
                    self.held.push(byte);
                    if matched + 1 == PREFIX.len() {
                        self.body.clear();
                        self.over = false;
                        self.scan = Scan::Body;
                    } else {
                        self.scan = Scan::Osc(matched + 1);
                    }
                } else {
                    text.extend_from_slice(&self.held);
                    self.held.clear();
                    self.scan = Scan::Other;
                    self.step_other(byte, text);
                }
            }
            Scan::Body => {
                if byte == 0x07 {
                    self.finish_body(parts);
                } else if byte == 0x1b {
                    self.scan = Scan::BodyEsc;
                } else {
                    self.push_body(byte);
                }
            }
            Scan::BodyEsc => {
                if byte == b'\\' {
                    self.finish_body(parts);
                } else {
                    // ESC that is not ST drops the report. Rescan this byte.
                    self.body.clear();
                    self.held.clear();
                    self.scan = Scan::Ground;
                    self.step(byte, text, parts);
                }
            }
            Scan::Other => self.step_other(byte, text),
            Scan::OtherEsc => {
                text.push(byte);
                if byte == b'\\' {
                    self.scan = Scan::Ground;
                } else if byte == 0x1b {
                    self.scan = Scan::OtherEsc;
                } else {
                    self.scan = Scan::Other;
                }
            }
        }
    }

    fn step_other(&mut self, byte: u8, text: &mut Vec<u8>) {
        text.push(byte);
        if byte == 0x07 {
            self.scan = Scan::Ground;
        } else if byte == 0x1b {
            self.scan = Scan::OtherEsc;
        }
    }

    fn push_body(&mut self, byte: u8) {
        if self.body.len() + PREFIX.len() >= REPORT_CAP {
            self.over = true;
        } else {
            self.body.push(byte);
        }
    }

    fn finish_body(&mut self, parts: &mut Vec<Part>) {
        if !self.over {
            parts.push(Part::Report(std::mem::take(&mut self.body)));
        } else {
            self.body.clear();
        }
        self.held.clear();
        self.scan = Scan::Ground;
    }
}

/// Text with every OSC 7701 sequence removed.
pub fn strip(bytes: &[u8]) -> Vec<u8> {
    let mut splitter = Splitter::default();
    let mut out = Vec::new();
    for part in splitter.scan(bytes) {
        if let Part::Text(text) = part {
            out.extend(text);
        }
    }
    out
}

/// `token`, `name`, and `state` from a report body, if the three fields are present.
pub fn parse(body: &[u8]) -> Option<(&str, &str, &str)> {
    let text = std::str::from_utf8(body).ok()?;
    let mut parts = text.split(';');
    let token = parts.next()?;
    let name = parts.next()?;
    let state = parts.next()?;
    if parts.next().is_some() || token.is_empty() {
        return None;
    }
    Some((token, name, state))
}

pub fn valid_state(state: &str) -> bool {
    matches!(
        state,
        "working" | "background" | "idle" | "blocked" | "done" | "clear"
    )
}

/// Chat text with control characters other than newline and tab removed, then trimmed.
/// `None` when empty, over 8,000 characters, or starting with `!` or `/`.
pub fn message_text(text: &str) -> Option<String> {
    let cleaned: String = text
        .chars()
        .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 8000
        || trimmed.starts_with('!')
        || trimmed.starts_with('/')
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// The hook command that reports `state` for `name`. Plain `printf`, so it needs no ptyra binary.
pub fn hook_printf(name: &str, state: &str) -> String {
    format!(
        "printf '\\033]7701;%s;{name};{state}\\007' \"$PTYRA_REPORT\" > \"${{PTYRA_TTY:-/dev/tty}}\" 2>/dev/null || true"
    )
}

/// Hands a reply or question to the server. Skipped when `PTYRA_HOOK` is empty.
pub fn hook_chat(agent: &str, kind: &str) -> String {
    format!("[ -n \"$PTYRA_HOOK\" ] && \"$PTYRA_HOOK\" hook {agent} {kind} || true")
}

/// Claude Code settings that report its state (M44). Panes pass them with `--settings` (M57).
pub fn claude_settings() -> serde_json::Value {
    let on = |state: &str| json!({"hooks": [{"type": "command", "command": hook_printf("claude", state)}]});
    let when = |matcher: &str, state: &str| {
        let mut entry = on(state);
        entry["matcher"] = json!(matcher);
        entry
    };
    // Quotes inside the event's strings are escaped, so a reply's text cannot match.
    let stop = format!(
        r#"case "$(cat)" in *'"background_tasks":[{{'*) {} ;; *) {} ;; esac"#,
        hook_printf("claude", "background"),
        hook_printf("claude", "done")
    );
    let mut permission = on("blocked");
    permission["hooks"].as_array_mut().expect("hooks").push(
        json!({"type": "command", "command": hook_chat("claude", "question"), "timeout": 610}),
    );
    let mut prompt = on("working");
    prompt["hooks"].as_array_mut().expect("hooks").push(json!({
        "type": "command",
        "command": "[ -n \"$PTYRA_HOOK\" ] && \"$PTYRA_HOOK\" hook claude watch \"$PPID\" || true"
    }));
    json!({"hooks": {
        // Not on `compact`, which happens in the middle of a turn.
        "SessionStart": [when("startup|resume|clear", "idle")],
        "UserPromptSubmit": [prompt],
        "PreToolUse": [on("working"), {"matcher":"Bash", "hooks":[{"type":"command", "command":hook_chat("claude", "guard")}]}],
        "PostToolUse": [on("working")],
        "PermissionRequest": [permission],
        // Not idle_prompt or auth notices: those are not the agent waiting on the human.
        "Notification": [when("permission_prompt,elicitation_dialog,elicitation_url_dialog", "blocked")],
        "Stop": [{"hooks": [
            {"type": "command", "command": stop},
            {"type": "command", "command": hook_chat("claude", "reply")},
        ]}],
        "SessionEnd": [on("clear")],
    }})
}

/// What a pane's `claude` and `codex` functions pass to the agent (M57).
pub fn agent_env() -> [(&'static str, String); 2] {
    [
        ("PTYRA_CLAUDE_SETTINGS", claude_settings().to_string()),
        ("PTYRA_CODEX_CONFIG", codex_config()),
    ]
}

/// Codex hooks that report its state. Panes pass them for one run (`codex_config`).
/// Codex runs a hook with the user's login shell, so each command names `sh`.
pub fn codex_hooks() -> serde_json::Value {
    let run = |script: String| {
        let command = format!("sh -c '{}'", script.replace('\'', "'\\''"));
        json!([{"hooks": [{"type": "command", "command": command}]}])
    };
    let with_chat = |mut groups: serde_json::Value, kind: &str| {
        let command = format!(
            "sh -c '{}'",
            hook_chat("codex", kind).replace('\'', "'\\''")
        );
        groups[0]["hooks"]
            .as_array_mut()
            .expect("hooks")
            .push(json!({"type": "command", "command": command}));
        groups
    };
    let on = |state: &str| run(hook_printf("codex", state));
    // Codex asks no permission for a question, so the tool is the only sign of one. Quotes
    // inside the event's strings are escaped, so other text cannot match.
    let unless = |tool: &str| {
        run(format!(
            r#"case "$(cat)" in *'"tool_name":"{tool}'*) {} ;; *) {} ;; esac"#,
            hook_printf("codex", "blocked"),
            hook_printf("codex", "working")
        ))
    };
    // `request_user_input_async` returns at once and its question outlives the turn. It is open
    // while the transcript has no user message after it.
    // ponytail: reads the last 16 MB, since a transcript can pass 200 MB and Codex waits here.
    let stop = run(format!(
        r#"t=$(sed -n 's/.*"transcript_path":"\([^"]*\)".*/\1/p'); if tail -c 16000000 "$t" 2>/dev/null | LC_ALL=C awk '/"type":"function_call".*"name":"request_user_input_async"/{{q=1}} /"type":"response_item".*"role":"user"/{{q=0}} END{{exit !q}}'; then {}; else {}; fi"#,
        hook_printf("codex", "blocked"),
        hook_printf("codex", "done")
    ));
    let mut pre = unless("request_user_input");
    let mut guard = run(hook_chat("codex", "guard"));
    guard[0]["matcher"] = json!("Bash");
    pre.as_array_mut().expect("groups").push(guard[0].clone());
    json!({
        "SessionStart": on("idle"),
        "UserPromptSubmit": on("working"),
        "PreToolUse": pre,
        "PostToolUse": unless("request_user_input_async\""),
        "PermissionRequest": with_chat(on("blocked"), "alert"),
        "Stop": with_chat(stop, "reply"),
        "Interrupt": on("idle"),
        "SessionEnd": on("clear"),
    })
}

/// `codex_hooks` as the value of one `codex -c`, which is TOML. In a file they would run in
/// Codex's shared background server, which has no pane.
pub fn codex_config() -> String {
    let hooks = codex_hooks();
    let mut events = Vec::new();
    for (event, groups) in hooks.as_object().expect("events") {
        let mut entries = Vec::new();
        for group in groups.as_array().expect("groups") {
            let mut listed = Vec::new();
            for hook in group["hooks"].as_array().expect("hooks") {
                let command = &hook["command"];
                let timeout = hook
                    .get("timeout")
                    .map(|timeout| format!(",timeout={timeout}"))
                    .unwrap_or_default();
                listed.push(format!(r#"{{type="command",command={command}{timeout}}}"#));
            }
            let matcher = group
                .get("matcher")
                .map(|matcher| format!("matcher={matcher},"))
                .unwrap_or_default();
            entries.push(format!("{{{matcher}hooks=[{}]}}", listed.join(",")));
        }
        events.push(format!("{event}=[{}]", entries.join(",")));
    }
    format!("hooks={{{}}}", events.join(","))
}

/// Grok hooks that report its state, for `~/.grok/hooks/ptyra.json`. Grok takes none for one run.
pub fn grok_hooks() -> serde_json::Value {
    let on = |state: &str| json!([{"hooks": [{"type": "command", "command": hook_printf("grok", state)}]}]);
    let with_chat = |mut groups: serde_json::Value, kind: &str| {
        groups[0]["hooks"]
            .as_array_mut()
            .expect("hooks")
            .push(json!({"type": "command", "command": hook_chat("grok", kind)}));
        groups
    };
    json!({"hooks": {
        "SessionStart": on("idle"),
        "UserPromptSubmit": on("working"),
        "PreToolUse": [on("working")[0], {"matcher":"Bash", "hooks":[{"type":"command", "command":hook_chat("grok", "guard")}]}],
        "PostToolUse": on("working"),
        "PostToolUseFailure": on("working"),
        "Notification": [{
            "matcher": "permission_prompt|elicitation_dialog",
            "hooks": with_chat(on("blocked"), "alert")[0]["hooks"],
        }],
        "Stop": with_chat(on("done"), "reply"),
        "StopFailure": on("done"),
        "StopCancelled": on("idle"),
        "SessionEnd": on("clear"),
    }})
}
