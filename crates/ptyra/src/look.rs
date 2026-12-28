//! Saved terminal colors and prompt style (M63). The font stays with the app.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The look stored in `{state}/look.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    #[serde(default)]
    pub colors: Option<Colors>,
    #[serde(default)]
    pub prompt: Prompt,
}

/// A named terminal palette. Each color is `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colors {
    pub name: String,
    pub foreground: String,
    pub background: String,
    pub cursor: String,
    pub ansi: [String; 16],
}

/// Prompt style for a new local zsh. `shell` leaves the user's prompt alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    #[serde(default = "shell_style")]
    pub style: String,
    #[serde(default = "default_items")]
    pub items: Vec<String>,
}

fn shell_style() -> String {
    "shell".into()
}

fn default_items() -> Vec<String> {
    vec!["path".into(), "branch".into(), "duration".into()]
}

impl Default for Prompt {
    fn default() -> Self {
        Self {
            style: shell_style(),
            items: default_items(),
        }
    }
}

impl Look {
    /// The saved look, or the default when the file is missing or damaged.
    pub fn load(state: &Path) -> Self {
        let Ok(bytes) = fs::read(state.join("look.json")) else {
            return Self::default();
        };
        let Ok(look) = serde_json::from_slice::<Look>(&bytes) else {
            return Self::default();
        };
        if look.validate() {
            look
        } else {
            Self::default()
        }
    }

    /// Writes `look.json` through a temporary file, mode 0600, then rename.
    pub fn save(&self, state: &Path) -> io::Result<()> {
        let temp = state.join(format!("look.json.{}", std::process::id()));
        let body = serde_json::to_vec(self).map_err(io::Error::other)?;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(&body)?;
        file.sync_all()?;
        fs::rename(&temp, state.join("look.json"))?;
        fs::set_permissions(state.join("look.json"), fs::Permissions::from_mode(0o600))?;
        Ok(())
    }

    /// True when colors, style, and items are all allowed.
    pub fn validate(&self) -> bool {
        if let Some(colors) = &self.colors {
            if !colors.valid() {
                return false;
            }
        }
        if !matches!(self.prompt.style.as_str(), "shell" | "simple" | "two-line") {
            return false;
        }
        let mut seen = Vec::new();
        for item in &self.prompt.items {
            if !matches!(item.as_str(), "path" | "branch" | "time" | "duration") {
                return false;
            }
            if seen.iter().any(|had| had == item) {
                return false;
            }
            seen.push(item.clone());
        }
        true
    }

    /// `PTYRA_PROMPT` for a new local zsh, or `None` when the shell keeps its own.
    pub fn prompt_env(&self) -> Option<String> {
        if self.prompt.style == "shell" {
            return None;
        }
        let order = ["path", "branch", "time", "duration"];
        let items: Vec<&str> = order
            .into_iter()
            .filter(|name| self.prompt.items.iter().any(|item| item == name))
            .collect();
        Some(format!("{}:{}", self.prompt.style, items.join(",")))
    }
}

impl Colors {
    fn valid(&self) -> bool {
        let name = self.name.chars().count();
        (1..=40).contains(&name)
            && hex(&self.foreground)
            && hex(&self.background)
            && hex(&self.cursor)
            && self.ansi.iter().all(|color| hex(color))
    }

    /// Foreground, background, cursor, then the 16 ANSI colors, as RGB bytes.
    pub fn rgb_bytes(&self) -> Option<[u8; 57]> {
        let mut out = [0u8; 57];
        let mut at = 0;
        for color in [&self.foreground, &self.background, &self.cursor]
            .into_iter()
            .chain(self.ansi.iter())
        {
            let [r, g, b] = parse_hex(color)?;
            out[at] = r;
            out[at + 1] = g;
            out[at + 2] = b;
            at += 3;
        }
        Some(out)
    }
}

fn hex(color: &str) -> bool {
    parse_hex(color).is_some()
}

fn parse_hex(color: &str) -> Option<[u8; 3]> {
    let bytes = color.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' || !bytes[1..].iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let n = |i: usize| u8::from_str_radix(color.get(i..i + 2)?, 16).ok();
    Some([n(1)?, n(3)?, n(5)?])
}
