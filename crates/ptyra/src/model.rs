//! One explicit prompt to the configured model. The reply is text for the command bus.

use std::env;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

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
    // The key and the prompt go to curl on stdin, never on argv, where `ps` would show them.
    let config = format!(
        "header = \"Content-Type: application/json\"\n\
         header = \"{}\"\n\
         data-binary = \"{}\"\n",
        quote(&format!("Authorization: Bearer {key}")),
        quote(&body)
    );
    let mut child = Command::new("curl")
        .args(["-sS", "-f", "-m", "20", "-X", "POST", "--config", "-", &url])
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
    let output = child.wait_with_output().map_err(|_| ())?;
    if !wrote {
        return Err(());
    }
    if !output.status.success() {
        return Err(());
    }
    let value: Value = serde_json::from_slice(&output.stdout).map_err(|_| ())?;
    reply_text(&value).ok_or(())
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
