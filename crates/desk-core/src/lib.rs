mod chat;
pub use chat::{chat_action, ChatAction};
#[cfg(unix)]
mod env;
mod extension;
#[cfg(windows)]
pub mod wsl;
#[cfg(unix)]
use ptyra::frame;
#[cfg(windows)]
#[path = "../../ptyra/src/frame.rs"]
pub mod frame;
mod location;
mod notifications;
mod server;
mod session;
use crate::frame::{Attrs, Buffer, WireCell};
#[cfg(unix)]
pub use env::login_env;
pub use extension::launch;
#[cfg(unix)]
pub use extension::open_extension;
pub use location::*;
pub use notifications::Notifications;
use serde::{Deserialize, Serialize};
#[cfg(unix)]
pub use server::stop_server;
pub use server::{find_or_start, Start};
pub use session::Session;
pub use std::io::Error;

#[derive(Default, Serialize, Clone, Debug)]
pub struct Update {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<Screen>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen_rows: Option<ScreenRows>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree: Option<Vec<TreeNode>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asks: Option<Vec<Ask>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Vec<Block>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<Agent>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrollback_rows: Option<u64>,
    /// The program in the shown pane takes the wheel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel: Option<bool>,
    /// The program in the shown pane takes the mouse.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mouse: Option<bool>,
}

/// A mouse button over a program's cell: `view.mouse` without the view.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Mouse {
    pub row: u16,
    pub col: u16,
    pub action: String,
    pub button: String,
    pub ctrl: bool,
    pub alt: bool,
}

/// Pending prompt-editor text from a `view.frame` `status` string.
/// `None` means the editor is closed. `Some("")` means it is open and empty.
pub fn editor_from_status(status: &str) -> Option<String> {
    if status == "edit" || status.starts_with("edit  exit ") {
        Some(String::new())
    } else {
        status.strip_prefix("edit ").map(str::to_owned)
    }
}
#[derive(Serialize, Clone, Debug)]
pub struct Status {
    pub lease: Option<String>,
    pub server: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}
#[derive(Serialize, Clone, Debug)]
pub struct TreeNode {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub workspace: String,
    pub tabs: Vec<Tab>,
}
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Tiles {
    #[serde(default)]
    pub dir: String,
    #[serde(default)]
    pub groups: Vec<Vec<String>>,
}
#[derive(Serialize, Clone, Debug)]
pub struct Tab {
    pub id: String,
    pub title: String,
    pub panes: Vec<Pane>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiles: Option<Tiles>,
}
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ReportedAgent {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub state: String,
}
#[derive(Serialize, Clone, Debug)]
pub struct Pane {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occupant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<ReportedAgent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoomed: Option<bool>,
    /// The host the pane's shell last reported (OSC 7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// The ssh destination the pane was started with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<String>,
    /// The chat this pane talks to, or none (M65, M66).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// The last message sent there came from chat.
    #[serde(default)]
    pub from_chat: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reply: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<PaneLabel>,
}
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct PaneLabel {
    pub extension: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}
#[derive(Serialize, Clone, Debug)]
pub struct Agent {
    pub pane: String,
    pub name: String,
    pub state: String,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Ask {
    pub id: String,
    pub pane: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occupant: Option<String>,
    pub prompt: String,
    pub choices: Vec<String>,
}
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub id: String,
    pub pane: String,
    pub command: String,
    /// The whole line as the shell reported it, when the report is verified.
    pub reported: Option<String>,
    pub exit: Option<i64>,
    pub duration_ms: Option<u64>,
    pub via: String,
    pub principal: String,
    pub state: String,
}
#[derive(Serialize, Clone, Debug)]
pub struct Screen {
    pub pane: String,
    pub seq: u64,
    pub buffer: Buffer,
    pub rows: Vec<Vec<Cell>>,
    pub palette: Vec<(u8, u8, u8, u8)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<Cursor>,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cursor {
    pub row: u32,
    pub col: u32,
    pub visible: bool,
    /// `block`, `bar` or `underline`. Absent from a server older than the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
}
#[derive(Serialize, Clone, Debug)]
pub struct Cell {
    pub text: String,
    pub width: u8,
    pub fg: Color,
    pub bg: Color,
    pub attrs: Attrs,
    pub underline: Underline,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}
#[derive(Serialize, Clone, Debug)]
pub struct Underline {
    pub style: String,
    pub color: Color,
}
#[derive(Serialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Color {
    Default,
    Indexed { index: u8 },
    Rgb { r: u8, g: u8, b: u8 },
}
impl From<crate::frame::Color> for Color {
    fn from(c: crate::frame::Color) -> Self {
        use crate::frame::Color::*;
        match c {
            Default => Self::Default,
            Indexed(index) => Self::Indexed { index },
            Rgb(r, g, b) => Self::Rgb { r, g, b },
        }
    }
}
impl From<WireCell> for Cell {
    fn from(c: WireCell) -> Self {
        Self {
            text: c.text,
            width: c.width,
            fg: c.fg.into(),
            bg: c.bg.into(),
            attrs: c.attrs,
            underline: Underline {
                style: c.underline.style,
                color: c.underline.color.into(),
            },
            link: c.link,
        }
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct ScreenRows {
    pub pane: String,
    pub base_seq: u64,
    pub seq: u64,
    pub buffer: Buffer,
    pub cursor: Option<Cursor>,
    pub rows: Vec<ScreenRow>,
}
#[derive(Serialize, Clone, Debug)]
pub struct ScreenRow {
    pub y: u16,
    pub cells: Vec<Cell>,
}
impl ScreenRows {
    fn new(screen: &Screen, cursor: Option<Cursor>) -> Self {
        Self {
            pane: screen.pane.clone(),
            base_seq: screen.seq,
            seq: screen.seq,
            buffer: screen.buffer.clone(),
            cursor,
            rows: vec![],
        }
    }
    pub fn apply(&self, screen: &mut Screen) {
        if screen.pane != self.pane || screen.seq != self.base_seq {
            return;
        }
        for row in &self.rows {
            screen.rows[usize::from(row.y)].clone_from(&row.cells);
        }
        screen.seq = self.seq;
        screen.buffer = self.buffer.clone();
        screen.cursor = self.cursor.clone();
    }
}
