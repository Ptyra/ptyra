//! Telegram Bot API over curl. The token stays on curl's stdin.

use serde_json::{json, Value};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const SERVICE: &str = "dev.ptyra.telegram";
const ACCOUNT: &str = "bot";

pub fn api_base() -> String {
    env::var("PTYRA_TELEGRAM_API").unwrap_or_else(|_| "https://api.telegram.org".into())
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
    data_dir().join("telegram.json")
}

pub fn load_token() -> Option<String> {
    if let Some(path) = env::var_os("PTYRA_TELEGRAM_STORE") {
        let text = fs::read_to_string(path).ok()?;
        let token = text.trim();
        return (!token.is_empty()).then(|| token.to_string());
    }
    credential(None).ok().filter(|token| !token.is_empty())
}

pub fn save_token(token: &str) -> Result<(), String> {
    if token.is_empty() || token.chars().any(char::is_control) {
        return Err("Invalid token".into());
    }
    if let Some(path) = env::var_os("PTYRA_TELEGRAM_STORE") {
        write_private(Path::new(&path), token.as_bytes()).map_err(|e| e.to_string())?;
        return Ok(());
    }
    credential(Some(token))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn delete_token() -> std::io::Result<()> {
    if let Some(path) = env::var_os("PTYRA_TELEGRAM_STORE") {
        return match fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    credential(Some("")).map(|_| ())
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

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(bytes)?;
    }
    fs::rename(tmp, path)?;
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn credential(change: Option<&str>) -> std::io::Result<String> {
    const TOOL: &str = "/usr/bin/security";
    let out = match change {
        None => Command::new(TOOL)
            .args(["find-generic-password", "-s", SERVICE, "-a", ACCOUNT, "-w"])
            .stderr(Stdio::null())
            .output()?,
        Some("") => {
            let out = Command::new(TOOL)
                .args(["delete-generic-password", "-s", SERVICE, "-a", ACCOUNT])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .output()?;
            if out.status.code() == Some(44) {
                return Ok(String::new());
            }
            out
        }
        Some(key) => {
            let quote = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
            let mut child = Command::new(TOOL)
                .arg("-i")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            child.stdin.take().unwrap().write_all(
                format!(
                    "add-generic-password -U -s \"{SERVICE}\" -a \"{ACCOUNT}\" -w \"{}\"\n",
                    quote(key)
                )
                .as_bytes(),
            )?;
            child.wait_with_output()?
        }
    };
    if !out.status.success() {
        return Err(std::io::Error::other("Keychain unavailable"));
    }
    let text = String::from_utf8(out.stdout).map_err(std::io::Error::other)?;
    Ok(text.strip_suffix('\n').unwrap_or(&text).into())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn credential(change: Option<&str>) -> std::io::Result<String> {
    let mut cmd = Command::new("secret-tool");
    match change {
        Some("") => cmd.arg("clear"),
        Some(_) => cmd.args(["store", "--label=Ptyra Telegram token"]),
        None => cmd.arg("lookup"),
    };
    let mut child = cmd
        .args(["service", SERVICE, "account", ACCOUNT])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    if let Some(key) = change {
        child.stdin.take().unwrap().write_all(key.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(std::io::Error::other("Credential store unavailable"));
    }
    Ok(String::from_utf8(out.stdout)
        .map_err(std::io::Error::other)?
        .trim_end()
        .into())
}

pub fn call(token: &str, method: &str, params: &Value, timeout: u64) -> Result<Value, CallError> {
    // The token is written into curl's config, so nothing in it may end the line or the quotes.
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-');
    if token.is_empty() || !token.bytes().all(plain) {
        return Err(CallError::Api("Invalid token".into()));
    }
    let url = format!("{}/bot{token}/{method}", api_base().trim_end_matches('/'));
    let body = params.to_string();
    let config = format!(
        "url = \"{}\"\n\
         header = \"Content-Type: application/json\"\n\
         data-binary = \"{}\"\n",
        quote(&url),
        quote(&body)
    );
    let mut child = Command::new("curl")
        .args([
            "-q",
            "-g",
            "-sS",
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
    let value: Value = serde_json::from_slice(&out.stdout).map_err(|_| CallError::Network)?;
    if value["ok"] == true {
        return Ok(value["result"].clone());
    }
    if value["error_code"] == 429 {
        let wait = value["parameters"]["retry_after"].as_u64().unwrap_or(1);
        return Err(CallError::Retry(wait.min(60)));
    }
    Err(CallError::Api(
        value["description"]
            .as_str()
            .unwrap_or("Telegram error")
            .to_string(),
    ))
}

fn quote(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

#[derive(Debug)]
pub enum CallError {
    Network,
    Retry(u64),
    Api(String),
}

pub fn send_text(token: &str, chat: i64, text: &str) -> Result<i64, CallError> {
    let result = call(
        token,
        "sendMessage",
        &json!({
            "chat_id": chat,
            "text": text,
            "disable_web_page_preview": true
        }),
        20,
    )?;
    Ok(result["message_id"].as_i64().unwrap_or(0))
}

pub fn send_ask(token: &str, chat: i64, text: &str, id: &str) -> Result<i64, CallError> {
    let result = call(
        token,
        "sendMessage",
        &json!({
            "chat_id": chat,
            "text": text,
            "disable_web_page_preview": true,
            "reply_markup": {
                "inline_keyboard": [[
                    {"text": "Yes", "callback_data": format!("allow:{id}")},
                    {"text": "No", "callback_data": format!("deny:{id}")}
                ]]
            }
        }),
        20,
    )?;
    Ok(result["message_id"].as_i64().unwrap_or(0))
}

pub fn close_ask(token: &str, chat: i64, message_id: i64, text: &str) -> Result<(), CallError> {
    let _ = call(
        token,
        "editMessageReplyMarkup",
        &json!({"chat_id": chat, "message_id": message_id, "reply_markup": {"inline_keyboard": []}}),
        20,
    );
    if !text.is_empty() {
        let _ = send_text(token, chat, text);
    }
    Ok(())
}

pub fn answer_callback(token: &str, id: &str) {
    let _ = call(
        token,
        "answerCallbackQuery",
        &json!({"callback_query_id": id}),
        10,
    );
}

pub fn get_me(token: &str) -> Result<String, CallError> {
    let me = call(token, "getMe", &json!({}), 15)?;
    Ok(me["username"]
        .as_str()
        .or_else(|| me["first_name"].as_str())
        .unwrap_or("bot")
        .to_string())
}

pub fn get_updates(token: &str, offset: i64, timeout: u64) -> Result<Vec<Value>, CallError> {
    let result = call(
        token,
        "getUpdates",
        &json!({"offset": offset, "timeout": timeout}),
        timeout + 10,
    )?;
    Ok(result.as_array().cloned().unwrap_or_default())
}

pub fn random_code() -> Result<String, String> {
    random_code_from("/dev/urandom")
}

pub fn random_code_from(path: &str) -> Result<String, String> {
    let mut bytes = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut file| {
            use std::io::Read;
            file.read_exact(&mut bytes)
        })
        .map_err(|_| "Could not make a pairing code".to_string())?;
    let n = u32::from_le_bytes(bytes) % 1_000_000;
    Ok(format!("{n:06}"))
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs()
}

pub enum Incoming {
    Text {
        update_id: i64,
        date: u64,
        from: i64,
        text: String,
        reply_to: Option<i64>,
        name: String,
    },
    Tap {
        update_id: i64,
        date: u64,
        from: i64,
        id: String,
        allow: bool,
        callback_id: String,
        message_id: i64,
    },
    Skip {
        update_id: i64,
        date: u64,
    },
}

pub fn sender_name(from: &Value) -> String {
    if let Some(username) = from["username"].as_str().filter(|name| !name.is_empty()) {
        return format!("@{username}");
    }
    if let Some(first) = from["first_name"].as_str().filter(|name| !name.is_empty()) {
        return first.to_string();
    }
    from["id"]
        .as_i64()
        .map(|id| id.to_string())
        .unwrap_or_default()
}

pub fn parse_update(update: &Value) -> Incoming {
    let update_id = update["update_id"].as_i64().unwrap_or(0);
    if let Some(query) = update.get("callback_query") {
        let date = query["message"]["date"].as_u64().unwrap_or(0);
        let chat_type = query["message"]["chat"]["type"].as_str().unwrap_or("");
        let from = query["from"]["id"].as_i64().unwrap_or(0);
        let data = query["data"].as_str().unwrap_or("");
        let callback_id = query["id"].as_str().unwrap_or("").to_string();
        let message_id = query["message"]["message_id"].as_i64().unwrap_or(0);
        if chat_type != "private" {
            return Incoming::Skip { update_id, date };
        }
        if let Some(id) = data.strip_prefix("allow:") {
            return Incoming::Tap {
                update_id,
                date,
                from,
                id: id.into(),
                allow: true,
                callback_id,
                message_id,
            };
        }
        if let Some(id) = data.strip_prefix("deny:") {
            return Incoming::Tap {
                update_id,
                date,
                from,
                id: id.into(),
                allow: false,
                callback_id,
                message_id,
            };
        }
        return Incoming::Skip { update_id, date };
    }
    if update.get("edited_message").is_some() {
        let date = update["edited_message"]["date"].as_u64().unwrap_or(0);
        return Incoming::Skip { update_id, date };
    }
    let Some(message) = update.get("message") else {
        return Incoming::Skip { update_id, date: 0 };
    };
    let date = message["date"].as_u64().unwrap_or(0);
    if message["chat"]["type"].as_str() != Some("private")
        || message.get("forward_date").is_some()
        || message.get("forward_origin").is_some()
        || message.get("forward_from").is_some()
    {
        return Incoming::Skip { update_id, date };
    }
    let from = message["from"]["id"].as_i64().unwrap_or(0);
    let text = message["text"].as_str().unwrap_or("").to_string();
    if text.is_empty() {
        return Incoming::Skip { update_id, date };
    }
    let reply_to = message["reply_to_message"]["message_id"].as_i64();
    Incoming::Text {
        update_id,
        date,
        from,
        text,
        reply_to,
        name: sender_name(&message["from"]),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_token_cannot_add_curl_options() {
        for token in [
            "",
            "1:a\nurl = \"file:///etc/hosts\"",
            "1:a\r",
            "1:a/../b",
            "1:a\"b",
        ] {
            let refused = super::get_me(token);
            assert!(
                matches!(&refused, Err(super::CallError::Api(why)) if why == "Invalid token"),
                "{token:?}: {refused:?}"
            );
        }
    }

    #[test]
    fn random_code_fails_when_source_cannot_be_read() {
        assert!(super::random_code_from("/no/such/ptyra-urandom").is_err());
        let code = super::random_code().expect("urandom");
        assert_eq!(code.len(), 6, "{code}");
        assert!(code.chars().all(|ch| ch.is_ascii_digit()), "{code}");
    }
}
