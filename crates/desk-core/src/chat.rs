use crate::{location, session::Rpc, Session};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    io::Write,
    io::{Error, Result},
};

const SERVICE: &str = "dev.ptyra.provider";

/// Apple's own `security` tool owns the items, so a rebuilt (ad-hoc signed) Ptyra reads them
/// without a prompt, and adding one takes milliseconds instead of the ~30 s an ad-hoc binary
/// spends on the Keychain's access list. The key goes on stdin, never on argv.
#[cfg(target_os = "macos")]
fn credential(account: &str, change: Option<&str>) -> Result<String> {
    use std::process::{Command, Stdio};
    const TOOL: &str = "/usr/bin/security";
    let out = match change {
        None => Command::new(TOOL)
            .args(["find-generic-password", "-s", SERVICE, "-a", account, "-w"])
            .stderr(Stdio::null())
            .output()?,
        Some("") => {
            let out = Command::new(TOOL)
                .args(["delete-generic-password", "-s", SERVICE, "-a", account])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .output()?;
            // 44 is errSecItemNotFound: forgetting a key that is not there is fine.
            if out.status.code() == Some(44) {
                return Ok(String::new());
            }
            out
        }
        Some(key) => {
            if account.chars().chain(key.chars()).any(char::is_control) {
                return Err(Error::other("Invalid credential"));
            }
            let quote = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
            let mut child = Command::new(TOOL)
                .arg("-i")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            child.stdin.take().unwrap().write_all(
                format!(
                    "add-generic-password -U -s \"{SERVICE}\" -a \"{}\" -w \"{}\"\n",
                    quote(account),
                    quote(key)
                )
                .as_bytes(),
            )?;
            child.wait_with_output()?
        }
    };
    if !out.status.success() {
        return Err(Error::other("Keychain unavailable"));
    }
    let text = String::from_utf8(out.stdout).map_err(Error::other)?;
    Ok(text.strip_suffix('\n').unwrap_or(&text).into())
}

#[cfg(all(unix, not(target_os = "macos")))]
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

fn private_file() -> OpenOptions {
    let options = OpenOptions::new();
    #[cfg(unix)]
    let options = {
        let mut options = options;
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
    };
    options
}

fn attach(name: &str, mime: &str, data: &str) -> Result<Value> {
    #[cfg(windows)]
    let bytes = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(Error::other)?
    };
    #[cfg(unix)]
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
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(&dir)?;
    let path = dir.join(format!(
        "{}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0),
        safe
    ));
    private_file()
        .write(true)
        .create_new(true)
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
    private_file()
        .write(true)
        .create(true)
        .truncate(false)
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
    #[cfg(unix)]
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
        #[cfg(unix)]
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn a_provider_key_never_reaches_the_preferences_file() {
        let root = std::env::temp_dir().join(format!("ptyra-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let loc = crate::Location {
            control: root.join("ptyra.sock"),
            grid_dir: root.clone(),
            state: root.clone(),
        };
        let colors = vec!["#112233"; 18];
        let sent: crate::location::Borders = serde_json::from_value(json!({
            "active": 0,
            "profiles": [{"name":"Default","colors":colors}],
            "providers": [{"name":"Local","base":"http://localhost:1/v1","models":"m","saved":true,"key":"sk-never-on-disk"}],
        }))
        .unwrap();
        loc.borders(Some(sent)).unwrap();
        let written = std::fs::read_to_string(root.join("borders.json")).unwrap();
        assert!(written.contains("Local"), "{written}");
        assert!(!written.contains("sk-never-on-disk"), "{written}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_saved_key_comes_back_from_the_credential_store_until_forgotten() {
        #[cfg(target_os = "linux")]
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
            eprintln!("skip: no desktop session bus for Secret Service");
            return;
        }
        let name = format!("ptyra-test-{}", std::process::id());
        let base = "http://localhost:1/v1".to_string();
        let store = |key: &str| {
            chat_action(ChatAction::Key {
                name: name.clone(),
                base: base.clone(),
                key: key.into(),
            })
        };
        store("sk-\"quoted\\ key").unwrap();
        let mut chat = json!({"saved": name, "base": base});
        supply_key(&mut chat).unwrap();
        assert_eq!(chat["key"], "sk-\"quoted\\ key");
        store("").unwrap();
        assert!(supply_key(&mut json!({"saved": name, "base": base})).is_err());
    }
}

#[cfg(windows)]
fn credential(account: &str, change: Option<&str>) -> Result<String> {
    use windows_sys::Win32::Security::Credentials::*;
    let mut name: Vec<u16> = format!("{SERVICE}/{account}")
        .encode_utf16()
        .chain([0])
        .collect();
    // Win32 borrows the name and key only for the call. CredReadW owns its
    // result until CredFree, so copy the blob before returning.
    unsafe {
        let ok = match change {
            Some("") => CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0),
            Some(key) => {
                let entry = CREDENTIALW {
                    Type: CRED_TYPE_GENERIC,
                    TargetName: name.as_mut_ptr(),
                    Persist: CRED_PERSIST_LOCAL_MACHINE,
                    CredentialBlobSize: key.len().try_into().map_err(Error::other)?,
                    CredentialBlob: key.as_ptr().cast_mut(),
                    ..Default::default()
                };
                CredWriteW(&entry, 0)
            }
            None => {
                let mut ptr = std::ptr::null_mut();
                if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
                    return Err(Error::last_os_error());
                }
                let entry = &*ptr;
                let key = if entry.CredentialBlobSize == 0 {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(
                        entry.CredentialBlob,
                        entry.CredentialBlobSize as usize,
                    )
                    .to_vec()
                };
                CredFree(ptr.cast());
                return String::from_utf8(key).map_err(Error::other);
            }
        };
        if ok == 0 {
            return Err(Error::last_os_error());
        }
    }
    Ok(String::new())
}
