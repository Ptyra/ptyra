use crate::{location, session::Rpc, Session};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    io::Write,
    io::{Error, Result},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
};

const SERVICE: &str = "dev.ptyra.provider";

#[cfg(target_os = "macos")]
fn credential(account: &str, change: Option<&str>) -> Result<String> {
    use security_framework::passwords::*;
    match change {
        None => String::from_utf8(get_generic_password(SERVICE, account).map_err(Error::other)?)
            .map_err(Error::other),
        Some("") => match delete_generic_password(SERVICE, account) {
            Err(e) if e.code() != -25300 => Err(Error::other(e)),
            _ => Ok(String::new()),
        },
        Some(key) => set_generic_password(SERVICE, account, key.as_bytes())
            .map(|_| String::new())
            .map_err(Error::other),
    }
}

#[cfg(not(target_os = "macos"))]
fn credential(account: &str, change: Option<&str>) -> Result<String> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut cmd = Command::new("secret-tool");
    match change {
        Some("") => cmd.arg("clear"),
        Some(_) => cmd.args(["store", "--label=Ptyra API key"]),
        None => cmd.arg("lookup"),
    };
    let mut child = cmd
        .args(["service", SERVICE, "account", account])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    if let Some(key) = change {
        child.stdin.take().unwrap().write_all(key.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(Error::other("Credential store unavailable"));
    }
    Ok(String::from_utf8(out.stdout)
        .map_err(Error::other)?
        .trim_end()
        .into())
}

fn account(name: &str, base: &str) -> String {
    json!([location().state, name, base]).to_string()
}

pub(crate) fn supply_key(chat: &mut Value) -> Result<()> {
    if let (Some(name), Some(base)) = (chat["saved"].as_str(), chat["base"].as_str()) {
        chat["key"] = Value::String(credential(&account(name, base), None)?);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChatAction {
    Key {
        name: String,
        base: String,
        key: String,
    },
    History {
        pane: String,
        #[serde(default)]
        append: Vec<Value>,
    },
    Subscription {
        provider: String,
        login: bool,
    },
    Attach {
        name: String,
        mime: String,
        data: String,
    },
}

pub fn chat_action(action: ChatAction) -> Result<Value> {
    match action {
        ChatAction::Key { name, base, key } => {
            if name.is_empty() || base.is_empty() || key.chars().any(char::is_control) {
                return Err(Error::other("Invalid credential"));
            }
            credential(&account(&name, &base), Some(&key))?;
            Ok(Value::Null)
        }
        ChatAction::History { pane, append } => {
            history(&location().state, &pane, append).map_err(Error::other)
        }
        ChatAction::Attach { name, mime, data } => attach(&name, &mime, &data),
        ChatAction::Subscription { provider, login } => {
            let (signin, verify, launch) = match provider.as_str() {
                "claude" => ("claude auth login", "claude auth status", "claude"),
                "codex" => ("codex login", "codex login status", "codex"),
                "grok" => ("grok login", "grok whoami", "grok"),
                _ => return Err(Error::other("Unknown provider")),
            };
            let loc = location();
            let session = Session::attach(&loc)?;
            let pane = session.create_tab()?;
            session.show(&pane)?;
            let ready = Rpc::connect(&loc)?.call(
                "pane.wait_for",
                json!({"pane":pane,"until":"prompt","timeout":4000}),
            )?;
            if ready["ready"] != true {
                return Err(Error::other("Shell not ready"));
            }
            let command = if login {
                format!("{signin} && {verify} && {launch}\r")
            } else {
                format!("{verify} && {launch}\r")
            };
            session.send_keys(&command)?;
            Ok(json!(pane))
        }
    }
}

fn attach(name: &str, mime: &str, data: &str) -> Result<Value> {
    let bytes =
        ptyra::base64_decode(data.as_bytes()).ok_or_else(|| Error::other("Invalid attachment"))?;
    if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
        return Err(Error::other("Invalid attachment"));
    }
    let safe: String = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("file")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = if safe.is_empty() || safe == "." || safe == ".." {
        "file".to_string()
    } else {
        safe
    };
    let dir = location().state.join("chat-files");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let path = dir.join(format!(
        "{}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0),
        safe
    ));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?
        .write_all(&bytes)?;
    Ok(json!({
        "path": path,
        "name": safe,
        "mime": mime,
    }))
}

fn history(root: &std::path::Path, pane: &str, append: Vec<Value>) -> Result<Value> {
    let path = root.join("chat.sqlite");
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&path)?;
    let db = rusqlite::Connection::open(path).map_err(Error::other)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS exchanges (id INTEGER PRIMARY KEY, pane TEXT NOT NULL, messages TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS by_pane ON exchanges(pane,id);").map_err(Error::other)?;
    if !append.is_empty() {
        db.execute(
            "INSERT INTO exchanges(pane,messages) VALUES (?,?)",
            rusqlite::params![pane, serde_json::to_string(&append)?],
        )
        .map_err(Error::other)?;
        return Ok(Value::Null);
    }
    let mut query = db
        .prepare("SELECT messages FROM exchanges WHERE pane=? ORDER BY id")
        .map_err(Error::other)?;
    let mut messages = Vec::<Value>::new();
    for row in query
        .query_map([pane], |row| row.get::<_, String>(0))
        .map_err(Error::other)?
    {
        messages.extend(serde_json::from_str::<Vec<Value>>(
            &row.map_err(Error::other)?,
        )?);
    }
    Ok(Value::Array(messages))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn messages_survive_reopen_in_order_and_stay_in_their_pane() {
        let root = std::env::temp_dir().join(format!("ptyra-chat-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let first = json!({"from":"You","text":"first"});
        let second = json!({"from":"Model","text":"second"});
        history(&root, "p1", vec![first.clone()]).unwrap();
        history(&root, "p1", vec![second.clone()]).unwrap();
        assert_eq!(history(&root, "p2", vec![]).unwrap(), json!([]));
        assert_eq!(
            history(&root, "p1", vec![]).unwrap(),
            json!([first, second])
        );
        let path = root.join("chat.sqlite");
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
