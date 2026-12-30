//! Slack Web API over curl. Tokens stay on curl's stdin.

use chat_core::{credential, write_private};
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

const SERVICE: &str = "dev.ptyra.slack";

#[derive(Debug)]
pub enum CallError {
    Network,
    Retry(u64),
    Api(String),
}

pub const UNREACHABLE: &str = "Slack is unreachable";

pub fn refused(error: CallError) -> String {
    match error {
        CallError::Api(message) => message,
        _ => UNREACHABLE.into(),
    }
}

pub fn api_base() -> String {
    env::var("PTYRA_SLACK_API").unwrap_or_else(|_| "https://slack.com/api".into())
}

pub fn testing() -> bool {
    env::var_os("PTYRA_SLACK_API").is_some()
}

pub fn data_dir() -> PathBuf {
    let home = PathBuf::from(env::var_os("HOME").unwrap_or_else(|| "/".into()));
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/ptyra")
    }
    #[cfg(not(target_os = "macos"))]
    {
        env::var_os("XDG_STATE_HOME")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/state"))
            .join("ptyra")
    }
}

pub fn state_path() -> PathBuf {
    data_dir().join("slack.json")
}

pub fn load_state() -> Value {
    fs::read_to_string(state_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}))
}

pub fn save_state(state: &Value) -> std::io::Result<()> {
    fs::create_dir_all(data_dir())?;
    write_private(&state_path(), state.to_string().as_bytes())
}

fn store_dir() -> Option<PathBuf> {
    env::var_os("PTYRA_SLACK_STORE").map(PathBuf::from)
}

fn token_ok(token: &str, prefix: &str) -> bool {
    token.starts_with(prefix)
        && token.len() > prefix.len()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub fn tokens_ok(app: &str, bot: &str) -> bool {
    token_ok(app, "xapp-") && token_ok(bot, "xoxb-")
}

pub fn load_tokens(team: &str) -> Option<(String, String)> {
    let text = if let Some(dir) = store_dir() {
        fs::read_to_string(dir.join(team)).ok()?
    } else {
        credential(SERVICE, team, None).ok()?
    };
    let value: Value = serde_json::from_str(text.trim()).ok()?;
    let app = value["app"].as_str()?.to_string();
    let bot = value["bot"].as_str()?.to_string();
    tokens_ok(&app, &bot).then_some((app, bot))
}

pub fn save_tokens(team: &str, app: &str, bot: &str) -> Result<(), String> {
    if !tokens_ok(app, bot) {
        return Err("Invalid token".into());
    }
    let body = json!({"app": app, "bot": bot}).to_string();
    if let Some(dir) = store_dir() {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        write_private(&dir.join(team), body.as_bytes()).map_err(|e| e.to_string())?;
        return Ok(());
    }
    credential(SERVICE, team, Some(&body))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn delete_tokens(team: &str) -> std::io::Result<()> {
    if let Some(dir) = store_dir() {
        return match fs::remove_file(dir.join(team)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    credential(SERVICE, team, Some("")).map(|_| ())
}

pub fn call(token: &str, method: &str, params: &Value, timeout: u64) -> Result<Value, CallError> {
    if !token_ok(token, "xapp-") && !token_ok(token, "xoxb-") {
        return Err(CallError::Api("Invalid token".into()));
    }
    let url = format!("{}/{}", api_base().trim_end_matches('/'), method);
    let body = params.to_string();
    let config = format!(
        "url = \"{}\"\n\
         header = \"Authorization: Bearer {}\"\n\
         header = \"Content-Type: application/json; charset=utf-8\"\n\
         data-binary = \"{}\"\n",
        quote(&url),
        quote(token),
        quote(&body)
    );
    let mut child = Command::new("curl")
        .args([
            "-q",
            "-g",
            "-sS",
            "-i",
            "-m",
            &timeout.to_string(),
            "-X",
            "POST",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| CallError::Network)?;
    child
        .stdin
        .take()
        .ok_or(CallError::Network)?
        .write_all(config.as_bytes())
        .map_err(|_| CallError::Network)?;
    let out = child.wait_with_output().map_err(|_| CallError::Network)?;
    if !out.status.success() {
        return Err(CallError::Network);
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let (status, retry, payload) = split_http(&raw);
    if status == 429 {
        return Err(CallError::Retry(retry.unwrap_or(1).clamp(1, 60)));
    }
    let value: Value = serde_json::from_str(payload).map_err(|_| CallError::Network)?;
    if value["ok"] == true {
        return Ok(value);
    }
    if value["error"] == "ratelimited" {
        return Err(CallError::Retry(retry.unwrap_or(1).clamp(1, 60)));
    }
    Err(CallError::Api(
        value["error"].as_str().unwrap_or("Slack error").to_string(),
    ))
}

fn split_http(raw: &str) -> (u16, Option<u64>, &str) {
    let Some((head, body)) = raw
        .split_once("\r\n\r\n")
        .or_else(|| raw.split_once("\n\n"))
    else {
        return (0, None, raw);
    };
    let mut status = 0u16;
    let mut retry = None;
    for (i, line) in head.lines().enumerate() {
        if i == 0 {
            status = line
                .split_whitespace()
                .nth(1)
                .and_then(|code| code.parse().ok())
                .unwrap_or(0);
        } else if let Some(value) = line
            .to_ascii_lowercase()
            .strip_prefix("retry-after:")
            .map(str::trim)
        {
            retry = value.parse().ok();
        }
    }
    (status, retry, body)
}

fn quote(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn auth_test(bot: &str) -> Result<(String, String, String), CallError> {
    let value = call(bot, "auth.test", &json!({}), 15)?;
    let id = value["team_id"].as_str().unwrap_or("").to_string();
    let name = value["team"].as_str().unwrap_or("").to_string();
    let bot_id = value["bot_id"]
        .as_str()
        .or_else(|| value["user_id"].as_str())
        .or_else(|| value["user"].as_str())
        .unwrap_or("")
        .to_string();
    if id.is_empty() {
        return Err(CallError::Api("Slack did not name the workspace".into()));
    }
    Ok((id, name, bot_id))
}

pub fn open_socket(app: &str) -> Result<String, CallError> {
    let value = call(app, "apps.connections.open", &json!({}), 15)?;
    let url = value["url"].as_str().unwrap_or("").to_string();
    if !socket_url_ok(&url) {
        return Err(CallError::Api("Slack gave an unexpected socket URL".into()));
    }
    Ok(url)
}

pub fn socket_url_ok(url: &str) -> bool {
    if testing() {
        return url.starts_with("ws://") || url.starts_with("wss://");
    }
    url.parse::<tungstenite::http::Uri>().is_ok_and(|uri| {
        uri.scheme_str() == Some("wss")
            && uri.host().is_some_and(|host| host.ends_with(".slack.com"))
    })
}

pub fn history(bot: &str, channel: &str, oldest: &str) -> Result<Vec<Value>, CallError> {
    pages(bot, "conversations.history", channel, None, oldest)
}

pub fn replies(bot: &str, channel: &str, ts: &str, oldest: &str) -> Result<Vec<Value>, CallError> {
    pages(bot, "conversations.replies", channel, Some(ts), oldest)
}

fn pages(
    bot: &str,
    method: &str,
    channel: &str,
    ts: Option<&str>,
    oldest: &str,
) -> Result<Vec<Value>, CallError> {
    let mut out = Vec::new();
    let mut cursor = String::new();
    loop {
        let mut params = json!({"channel": channel, "limit": 200});
        if !oldest.is_empty() {
            params["oldest"] = json!(oldest);
        }
        if let Some(ts) = ts {
            params["ts"] = json!(ts);
        }
        if !cursor.is_empty() {
            params["cursor"] = json!(cursor);
        }
        let value = call(bot, method, &params, 20)?;
        if let Some(rows) = value["messages"].as_array() {
            out.extend(rows.iter().cloned());
        }
        cursor = value["response_metadata"]["next_cursor"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if cursor.is_empty() || value["has_more"] != true {
            break;
        }
    }
    Ok(out)
}

pub fn post(
    bot: &str,
    channel: &str,
    text: &str,
    notice: &str,
    thread: Option<&str>,
    ask: Option<&str>,
) -> Result<String, CallError> {
    let shown = clip(text, 3000);
    let mut blocks = vec![json!({
        "type": "section",
        "expand": true,
        "text": {"type": "plain_text", "text": shown, "emoji": false}
    })];
    if let Some(id) = ask {
        if text.chars().count() <= 3000 {
            blocks.push(json!({
                "type": "actions",
                "elements": [
                    {"type": "button", "text": {"type": "plain_text", "text": "Yes", "emoji": false}, "value": format!("allow:{id}"), "action_id": "allow"},
                    {"type": "button", "text": {"type": "plain_text", "text": "No", "emoji": false}, "value": format!("deny:{id}"), "action_id": "deny"}
                ]
            }));
        }
    }
    let mut params = json!({
        "channel": channel,
        "text": escape(notice),
        "blocks": blocks,
        "unfurl_links": false,
        "unfurl_media": false
    });
    if let Some(thread) = thread.filter(|ts| !ts.is_empty()) {
        params["thread_ts"] = json!(thread);
    }
    let value = call(bot, "chat.postMessage", &params, 20)?;
    Ok(value["ts"]
        .as_str()
        .or_else(|| value["message"]["ts"].as_str())
        .unwrap_or("")
        .to_string())
}

pub fn update(bot: &str, channel: &str, ts: &str, text: &str) -> Result<(), CallError> {
    let shown = clip(text, 3000);
    let params = json!({
        "channel": channel,
        "ts": ts,
        "as_user": true,
        "text": escape(&first_line(text)),
        "blocks": [{
            "type": "section",
            "expand": true,
            "text": {"type": "plain_text", "text": shown, "emoji": false}
        }]
    });
    call(bot, "chat.update", &params, 20).map(|_| ())
}

pub fn first_line(text: &str) -> String {
    text.lines()
        .next()
        .unwrap_or(text)
        .chars()
        .take(150)
        .collect()
}

fn clip(text: &str, cap: usize) -> String {
    if text.is_empty() {
        return " ".into();
    }
    text.chars().take(cap).collect()
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn undo(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        if let Some(end) = rest.find('>') {
            let inner = &rest[..end];
            rest = &rest[end + 1..];
            if let Some((url, label)) = inner.split_once('|') {
                if looks_link(url) {
                    // Slack links a typed address by itself. A label that is not the address
                    // must not hide where the link goes.
                    if label.is_empty() || url.ends_with(label) {
                        out.push_str(if label.is_empty() { url } else { label });
                    } else {
                        out.push_str(&format!("{label} ({url})"));
                    }
                    continue;
                }
            } else if looks_link(inner) {
                out.push_str(inner);
                continue;
            }
            out.push('<');
            out.push_str(inner);
            out.push('>');
        } else {
            out.push('<');
            out.push_str(rest);
            rest = "";
        }
    }
    out.push_str(rest);
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn looks_link(text: &str) -> bool {
    text.contains("://") || text.starts_with("mailto:")
}

pub fn random_code() -> Result<String, String> {
    let mut bytes = [0u8; 4];
    fs::File::open("/dev/urandom")
        .and_then(|mut file| {
            use std::io::Read;
            file.read_exact(&mut bytes)
        })
        .map_err(|_| "Could not make a pairing code".to_string())?;
    let n = u32::from_le_bytes(bytes) % 1_000_000;
    Ok(format!("{n:06}"))
}

pub fn now_secs() -> u64 {
    if let Some(dir) = store_dir() {
        if let Ok(text) = fs::read_to_string(dir.join("now")) {
            if let Ok(now) = text.trim().parse() {
                return now;
            }
        }
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs()
}

pub fn ts_secs(ts: &str) -> u64 {
    ts.split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

pub fn manifest_link() -> String {
    let manifest = json!({
        "_metadata": {"major_version": 1},
        "display_information": {"name": "ptyra"},
        "features": {
            "bot_user": {"display_name": "ptyra", "always_online": false},
            "app_home": {
                "home_tab_enabled": false,
                "messages_tab_enabled": true,
                "messages_tab_read_only_enabled": false
            }
        },
        "oauth_config": {"scopes": {"bot": ["im:history", "chat:write"]}},
        "settings": {
            "event_subscriptions": {"bot_events": ["message.im"]},
            "interactivity": {"is_enabled": true},
            "socket_mode_enabled": true,
            "org_deploy_enabled": false,
            "token_rotation_enabled": false
        }
    });
    format!(
        "https://api.slack.com/apps?new_app=1&manifest_json={}",
        url_encode(&manifest.to_string())
    )
}

fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_comes_back_as_typed() {
        for (sent, typed) in [
            ("a &amp;&amp; b &lt;c&gt;", "a && b <c>"),
            ("write &amp;lt; here", "write &lt; here"),
            ("<http://example.com|example.com>", "example.com"),
            ("<https://a.b/?x=1&amp;y=2>", "https://a.b/?x=1&y=2"),
            ("<https://a.b/c|the docs>", "the docs (https://a.b/c)"),
            ("<mailto:a@b.c|a@b.c>", "a@b.c"),
        ] {
            assert_eq!(undo(sent), typed);
        }
    }

    #[test]
    fn only_slacks_own_sockets_are_opened() {
        assert!(socket_url_ok("wss://wss-primary.slack.com/link/?ticket=1"));
        for url in [
            "ws://wss.slack.com/",
            "wss://slack.com.evil.example/",
            "wss://a.slack.com:443@evil.example/",
            "wss://evil.example?a.slack.com",
            "wss://evil.example#a.slack.com",
        ] {
            assert!(!socket_url_ok(url), "{url}");
        }
    }
}
