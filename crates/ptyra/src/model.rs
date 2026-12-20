//! One explicit prompt to the configured model. The reply is text for the command bus.

use std::collections::HashSet;
use std::env;
use std::io::{Read, Write};
use std::os::unix::{fs::DirBuilderExt, process::CommandExt};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

#[derive(serde::Deserialize)]
pub(crate) struct ChatFile {
    name: String,
    #[serde(default)]
    mime: String,
    data: String,
}

/// One earlier exchange in the pane's chat, from any model. The client trims it to a budget.
#[derive(serde::Deserialize)]
pub(crate) struct Turn {
    role: String,
    text: String,
}

#[derive(serde::Deserialize)]
pub(crate) struct Chat {
    pub prompt: String,
    #[serde(default)]
    history: Vec<Turn>,
    subscription: Option<Subscription>,
    #[serde(default)]
    base: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    key: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    files: Vec<ChatFile>,
}

fn cancels() -> &'static Mutex<HashSet<String>> {
    static CANCELS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    CANCELS.get_or_init(|| Mutex::new(HashSet::new()))
}

pub(crate) fn cancel(id: &str) {
    if !id.is_empty() {
        cancels().lock().unwrap().insert(id.to_string());
    }
}

fn cancelled(id: &str) -> bool {
    !id.is_empty() && cancels().lock().unwrap().contains(id)
}

fn clear_cancel(id: &str) {
    if !id.is_empty() {
        cancels().lock().unwrap().remove(id);
    }
}

fn safe_name(name: &str) -> String {
    let trimmed = name.rsplit(['/', '\\']).next().unwrap_or("file");
    let cleaned: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file".into()
    } else {
        cleaned
    }
}

fn decode_files(files: &[ChatFile]) -> Result<Vec<(String, String, Vec<u8>)>, ()> {
    let mut out = Vec::new();
    for file in files {
        let bytes = crate::base64_decode(file.data.as_bytes()).ok_or(())?;
        if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
            return Err(());
        }
        out.push((safe_name(&file.name), file.mime.clone(), bytes));
    }
    Ok(out)
}

pub(crate) fn chat(chat: Chat) -> Result<String, ()> {
    let result = chat_inner(&chat);
    clear_cancel(&chat.id);
    result
}

fn chat_inner(chat: &Chat) -> Result<String, ()> {
    if cancelled(&chat.id) {
        return Err(());
    }
    let files = decode_files(&chat.files)?;
    if chat.prompt.trim().is_empty() && files.is_empty() {
        return Err(());
    }
    if let Some(provider) = &chat.subscription {
        return subscription(
            provider,
            &transcript(&chat.history, &chat.prompt)?,
            &chat.id,
            &files,
        );
    }
    let url = url::Url::parse(&chat.base).map_err(|_| ())?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (local && url.scheme() == "http"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || (chat.prompt.trim().is_empty() && files.is_empty())
        || chat.model.trim().is_empty()
        || chat.key.chars().any(char::is_control)
    {
        return Err(());
    }
    let endpoint = format!("{}/chat/completions", url.as_str().trim_end_matches('/'));
    let content = api_content(&chat.prompt, &files);
    let mut messages = chat
        .history
        .iter()
        .map(|turn| roled(turn).map(|role| json!({"role":role,"content":turn.text})))
        .collect::<Result<Vec<_>, ()>>()?;
    messages.push(json!({"role":"user","content":content}));
    let body = json!({"model":chat.model,"messages":messages});
    let value = post(&endpoint, &chat.key, &body.to_string(), &chat.id)?;
    reply_content(&value["choices"][0]["message"]["content"]).ok_or(())
}

fn roled(turn: &Turn) -> Result<&'static str, ()> {
    match turn.role.as_str() {
        "user" => Ok("user"),
        "assistant" => Ok("assistant"),
        _ => Err(()),
    }
}

/// A one-shot CLI has no message list, so earlier turns go ahead of the new message as text.
fn transcript(history: &[Turn], prompt: &str) -> Result<String, ()> {
    if history.is_empty() {
        return Ok(prompt.to_string());
    }
    let mut text = String::from(
        "Conversation so far in this chat (earlier replies may come from other assistants):\n",
    );
    for turn in history {
        let who = if roled(turn)? == "user" {
            "User"
        } else {
            "Assistant"
        };
        text.push_str(&format!("\n{who}: {}\n", turn.text));
    }
    text.push_str(&format!("\nNew message from the user:\n{prompt}"));
    Ok(text)
}

fn api_content(prompt: &str, files: &[(String, String, Vec<u8>)]) -> Value {
    if files.is_empty() {
        return json!(prompt);
    }
    let mut parts = Vec::new();
    if !prompt.trim().is_empty() {
        parts.push(json!({"type":"text","text":prompt}));
    }
    for (name, mime, bytes) in files {
        if mime.starts_with("image/") {
            parts.push(json!({
                "type":"image_url",
                "image_url":{"url": format!("data:{mime};base64,{}", crate::base64(bytes))}
            }));
        } else if let Ok(text) = std::str::from_utf8(bytes) {
            parts.push(json!({"type":"text","text": format!("File {name}:\n{text}")}));
        } else {
            parts.push(json!({"type":"text","text": format!("Attached file {name} ({mime}).")}));
        }
    }
    json!(parts)
}

fn reply_content(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str().filter(|s| !s.is_empty()) {
        return Some(text.to_string());
    }
    let parts = value.as_array()?;
    let text = parts
        .iter()
        .filter_map(|part| part.get("text").and_then(|text| text.as_str()))
        .collect::<Vec<_>>()
        .join("");
    (!text.is_empty()).then_some(text)
}

pub(crate) fn complete(prompt: &str) -> Result<String, ()> {
    let key = env::var("XAI_API_KEY").unwrap_or_default();
    if key.is_empty() || prompt.is_empty() {
        return Err(());
    }
    let base = env::var("PTYRA_MODEL_URL").unwrap_or_else(|_| "https://api.x.ai/v1".to_string());
    let model = env::var("PTYRA_MODEL").unwrap_or_else(|_| "grok-4.7".to_string());
    let url = format!("{}/responses", base.trim_end_matches('/'));
    let body = json!({
        "model": model,
        "input": prompt,
        "store": false
    })
    .to_string();
    reply_text(&post(&url, &key, &body, "")?).ok_or(())
}

fn post(url: &str, key: &str, body: &str, id: &str) -> Result<Value, ()> {
    // The key and the prompt go to curl on stdin, never on argv, where `ps` would show them.
    let config = format!(
        "header = \"Content-Type: application/json\"\n\
         header = \"{}\"\n\
         data-binary = \"{}\"\n",
        quote(&format!("Authorization: Bearer {key}")),
        quote(body)
    );
    let mut child = Command::new("curl")
        .args([
            "-q", "-g", "-sS", "-f", "-m", "20", "-X", "POST", "--config", "-", url,
        ])
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    let wrote = child
        .stdin
        .take()
        .map(|mut stdin| stdin.write_all(config.as_bytes()).is_ok())
        .unwrap_or(false);
    if !wrote {
        let _ = child.kill();
        return Err(());
    }
    let start = Instant::now();
    loop {
        if cancelled(id) {
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.wait();
            return Err(());
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(()),
            Ok(None) if start.elapsed() < Duration::from_secs(25) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.wait();
                return Err(());
            }
        }
    }
    let mut stdout = Vec::new();
    child
        .stdout
        .take()
        .ok_or(())?
        .read_to_end(&mut stdout)
        .map_err(|_| ())?;
    serde_json::from_slice(&stdout).map_err(|_| ())
}

/// A curl config string value: backslash and double quote are escaped.
fn quote(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn reply_text(value: &Value) -> Option<String> {
    let items = value.get("output")?.as_array()?;
    for item in items {
        let Some(parts) = item.get("content").and_then(|content| content.as_array()) else {
            continue;
        };
        for part in parts {
            if part.get("type").and_then(|kind| kind.as_str()) != Some("output_text") {
                continue;
            }
            if let Some(text) = part.get("text").and_then(|text| text.as_str()) {
                if !text.is_empty() {
                    return Some(text.to_string());
                }
            }
        }
    }
    None
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Subscription {
    Claude,
    Codex,
    Grok,
}

fn subscription(
    provider: &Subscription,
    prompt: &str,
    id: &str,
    files: &[(String, String, Vec<u8>)],
) -> Result<String, ()> {
    if (prompt.trim().is_empty() && files.is_empty()) || prompt.len() > 128 * 1024 {
        return Err(());
    }
    // Keep the CLI away from project instructions, hooks and workspace files.
    let dir = env::temp_dir().join(format!("ptyra-chat-{}", crate::random_hex(16).ok_or(())?));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|_| ())?;
    let mut attached = prompt.to_string();
    for (name, _, bytes) in files {
        let path = dir.join(name);
        std::fs::write(&path, bytes).map_err(|_| ())?;
        if !attached.is_empty() {
            attached.push('\n');
        }
        attached.push_str(&format!("Attached file: {}", path.display()));
    }
    let run = |program: &str, args: &[&str], input: &str, seconds: u64| {
        let mut cmd = Command::new(program);
        cmd.current_dir(&dir).args(args).env_clear();
        for key in [
            "HOME",
            "PATH",
            "LANG",
            "TMPDIR",
            "USER",
            "LOGNAME",
            "CODEX_HOME",
            "GROK_HOME",
            "CLAUDE_CONFIG_DIR",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
        ] {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
        run_cli(
            cmd,
            input,
            Duration::from_secs(seconds),
            args == ["login", "status"],
            id,
        )
    };
    let reply = (|| match provider {
        Subscription::Claude => {
            let status = run("claude", &["auth", "status"], "", 8)?;
            let auth: Value = serde_json::from_str(&status).map_err(|_| ())?;
            if auth["loggedIn"] != true || auth["authMethod"] != "claude.ai" {
                return Err(());
            }
            run(
                "claude",
                &[
                    "--print",
                    "--safe-mode",
                    "--restricted",
                    "--strict-mcp-config",
                    "--disable-slash-commands",
                    "--no-session-persistence",
                    "--tools",
                    if files.is_empty() { "" } else { "Read" },
                    "--permission-mode",
                    "dontAsk",
                    "--permission-prompts",
                    "none",
                    "--output-format",
                    "text",
                    "--no-chrome",
                ],
                &attached,
                47,
            )
        }
        Subscription::Codex => {
            let status = run("codex", &["login", "status"], "", 8)?;
            if !status.contains("ChatGPT") {
                return Err(());
            }
            run(
                "codex",
                &[
                    "exec",
                    "--ephemeral",
                    "--skip-git-repo-check",
                    "--ignore-user-config",
                    "--ignore-rules",
                    "--sandbox",
                    "read-only",
                    "--no-subagents",
                    "--disable",
                    "shell_tool",
                    "--disable",
                    "apps",
                    "--disable",
                    "plugins",
                    "--disable",
                    "hooks",
                    "-c",
                    "forced_login_method=\"chatgpt\"",
                    "-c",
                    "web_search=\"disabled\"",
                    "-",
                ],
                &attached,
                47,
            )
        }
        Subscription::Grok => {
            let status = run("grok", &["whoami", "--format", "json"], "", 8)?;
            let auth: Value = serde_json::from_str(&status).map_err(|_| ())?;
            if auth["isAuthenticated"] != true || auth["hasAccessToken"] != true {
                return Err(());
            }
            run(
                "grok",
                &[
                    "--no-memory",
                    "--no-subagents",
                    "--disable-web-search",
                    "--permission-mode",
                    "dontAsk",
                    "--tools",
                    if files.is_empty() { "" } else { "Read" },
                    "--prompt-file",
                    "/dev/stdin",
                ],
                &attached,
                47,
            )
        }
    })();
    let _ = std::fs::remove_dir_all(dir);
    reply
}

fn run_cli(
    mut cmd: Command,
    input: &str,
    timeout: Duration,
    status: bool,
    id: &str,
) -> Result<String, ()> {
    let mut child = cmd
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if status {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .map_err(|_| ())?;
    let mut stdin = child.stdin.take().ok_or(())?;
    let stdout = child.stdout.take().ok_or(())?;
    // Codex reports login status on stderr. Never include diagnostics in a chat reply.
    let stderr = child.stderr.take();
    let bytes = input.as_bytes().to_vec();
    std::thread::spawn(move || {
        let _ = stdin.write_all(&bytes);
    });
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = tx.send(
            stdout
                .take(1_048_577)
                .read_to_string(&mut text)
                .map(|_| text),
        );
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(()),
            Ok(None) if cancelled(id) => {
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.wait();
                return Err(());
            }
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                // The child owns a fresh process group, including any CLI helpers.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.wait();
                return Err(());
            }
        }
    }
    let mut text = rx
        .recv_timeout(Duration::from_secs(1))
        .map_err(|_| ())?
        .map_err(|_| ())?;
    if let Some(mut stderr) = stderr {
        stderr.read_to_string(&mut text).map_err(|_| ())?;
    }
    if text.len() > 1_048_576 || text.trim().is_empty() {
        return Err(());
    }
    Ok(text.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscription_only_accepts_supported_clis_and_nonempty_prompts() {
        assert!(
            serde_json::from_value::<Chat>(json!({"subscription":"other","prompt":"hello"}))
                .is_err()
        );
        for provider in ["claude", "codex", "grok"] {
            assert!(chat(
                serde_json::from_value(json!({"subscription":provider,"prompt":"  "})).unwrap()
            )
            .is_err());
        }
    }

    #[test]
    fn earlier_turns_from_any_model_lead_the_new_message() {
        let history: Vec<Turn> = serde_json::from_value(json!([
            {"role":"user","text":"q1"},{"role":"assistant","text":"a1"}
        ]))
        .unwrap();
        let text = transcript(&history, "q2").unwrap();
        let (q1, a1, q2) = (
            text.find("User: q1").unwrap(),
            text.find("Assistant: a1").unwrap(),
            text.find("q2").unwrap(),
        );
        assert!(q1 < a1 && a1 < q2, "{text}");
        assert_eq!(transcript(&[], "q2").unwrap(), "q2");
        let bad: Vec<Turn> = serde_json::from_value(json!([{"role":"system","text":"x"}])).unwrap();
        assert!(transcript(&bad, "q2").is_err());
    }

    #[test]
    fn cli_reply_excludes_diagnostics_and_times_out() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "echo diagnostic >&2; cat"]);
        assert_eq!(
            run_cli(cmd, "Hello", Duration::from_secs(3), false, "").unwrap(),
            "Hello"
        );
        let mut slow = Command::new("/bin/sleep");
        slow.arg("5");
        assert!(run_cli(slow, "", Duration::from_millis(50), false, "").is_err());
    }
}
