//! Length-prefixed frames. The payload is CBOR. Unknown types are skipped.
//! Unknown fields inside a known payload are ignored because these types do
//! not deny them.

use serde::{Deserialize, Serialize};

/// Body size limit, including the 2-byte type. 16 MiB.
pub const MAX_FRAME: u32 = 16 * 1024 * 1024;

const SNAPSHOT: u16 = 1;
const GRID_DIFF: u16 = 2;
const IMAGE: u16 = 3;
/// Pulled scrollback. A v1 grid decode skips this frame.
pub const SCROLLBACK: u16 = 7;

/// One decoded image (M30). A larger one is dropped and the grid is unchanged.
pub const IMAGE_CAP: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Buffer {
    Primary,
    Alt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Color {
    #[default]
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Attrs {
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub strike: bool,
    pub blink: bool,
    pub inverse: bool,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Underline {
    pub style: String,
    #[serde(default)]
    pub color: Color,
}

impl Default for Underline {
    fn default() -> Self {
        Self {
            style: "none".to_string(),
            color: Color::Default,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireCell {
    pub text: String,
    pub width: u8,
    #[serde(default)]
    pub fg: Color,
    #[serde(default)]
    pub bg: Color,
    #[serde(default)]
    pub attrs: Attrs,
    #[serde(default)]
    pub underline: Underline,
    #[serde(default)]
    pub link: Option<String>,
}

impl WireCell {
    pub fn new(text: &str, width: u8) -> Self {
        Self {
            text: text.to_string(),
            width,
            fg: Color::Default,
            bg: Color::Default,
            attrs: Attrs::default(),
            underline: Underline::default(),
            link: None,
        }
    }
}

/// Groups cells of one style. A width-2 glyph stays with its width-0 spacer.
pub fn runs(cells: &[WireCell]) -> Vec<Run> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < cells.len() {
        let start = index;
        index += 1;
        if cells[start].width == 2 && index < cells.len() && cells[index].width == 0 {
            index += 1;
        }
        while index < cells.len() && same_style(&cells[index - 1], &cells[index]) {
            if cells[index].width == 2 && index + 1 < cells.len() && cells[index + 1].width == 0 {
                index += 2;
            } else {
                index += 1;
            }
        }
        out.push(Run(cells[start..index].to_vec()));
    }
    out
}

fn same_style(left: &WireCell, right: &WireCell) -> bool {
    left.fg == right.fg
        && left.bg == right.bg
        && left.attrs == right.attrs
        && left.underline == right.underline
        && left.link == right.link
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run(pub Vec<WireCell>);

impl std::ops::Deref for Run {
    type Target = [WireCell];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub pane: String,
    pub seq: u64,
    pub buffer: Buffer,
    pub rows: Vec<Vec<WireCell>>,
    #[serde(default)]
    pub palette: Vec<(u8, u8, u8, u8)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowSpan {
    pub y: u16,
    pub cells: Vec<WireCell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GridDiff {
    pub pane: String,
    pub seq: u64,
    pub base_seq: u64,
    pub buffer: Buffer,
    pub rows: Vec<RowSpan>,
}

/// One decoded Kitty image and the cell it was placed at (M30). It is not cells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImageFrame {
    pub pane: String,
    pub seq: u64,
    pub bytes: Vec<u8>,
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub row: u16,
    #[serde(default)]
    pub col: u16,
    /// Kitty `f`: 100 is PNG, 24 and 32 are raw RGB and RGBA.
    #[serde(default)]
    pub format: u32,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerFrame {
    Snapshot(Snapshot),
    GridDiff(GridDiff),
    Image(ImageFrame),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    Truncated,
    TooLarge,
    BadLength,
    Payload,
}

pub fn encode(frame: &ServerFrame) -> Result<Vec<u8>, FrameError> {
    let mut payload = Vec::new();
    let ty = match frame {
        ServerFrame::Snapshot(snapshot) => {
            ciborium::into_writer(snapshot, &mut payload).map_err(|_| FrameError::Payload)?;
            SNAPSHOT
        }
        ServerFrame::GridDiff(diff) => {
            ciborium::into_writer(diff, &mut payload).map_err(|_| FrameError::Payload)?;
            GRID_DIFF
        }
        ServerFrame::Image(image) => {
            if image.bytes.len() > IMAGE_CAP {
                return Err(FrameError::TooLarge);
            }
            ciborium::into_writer(image, &mut payload).map_err(|_| FrameError::Payload)?;
            IMAGE
        }
    };
    wrap(ty, &payload)
}

pub fn encode_image(pane: &str, seq: u64, bytes: &[u8]) -> Result<Vec<u8>, FrameError> {
    encode(&ServerFrame::Image(ImageFrame {
        pane: pane.to_string(),
        seq,
        bytes: bytes.to_vec(),
        ..ImageFrame::default()
    }))
}

pub fn wrap(ty: u16, payload: &[u8]) -> Result<Vec<u8>, FrameError> {
    let len = payload.len().checked_add(2).ok_or(FrameError::TooLarge)?;
    if len > usize::try_from(MAX_FRAME).expect("max fits") {
        return Err(FrameError::TooLarge);
    }
    let mut out = Vec::with_capacity(4 + len);
    out.extend_from_slice(
        &u32::try_from(len)
            .map_err(|_| FrameError::TooLarge)?
            .to_le_bytes(),
    );
    out.extend_from_slice(&ty.to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

pub fn decode_all(mut input: &[u8]) -> Result<Vec<ServerFrame>, FrameError> {
    let mut frames = Vec::new();
    while !input.is_empty() {
        if input.len() < 4 {
            return Err(FrameError::Truncated);
        }
        let len = u32::from_le_bytes(input[0..4].try_into().expect("4 bytes"));
        if len > MAX_FRAME {
            return Err(FrameError::TooLarge);
        }
        if len < 2 {
            return Err(FrameError::BadLength);
        }
        let len = len as usize;
        if input.len() < 4 + len {
            return Err(FrameError::Truncated);
        }
        let ty = u16::from_le_bytes(input[4..6].try_into().expect("2 bytes"));
        let payload = &input[6..4 + len];
        input = &input[4 + len..];
        match ty {
            SNAPSHOT => frames.push(ServerFrame::Snapshot(read_payload(payload)?)),
            GRID_DIFF => frames.push(ServerFrame::GridDiff(read_payload(payload)?)),
            IMAGE => frames.push(ServerFrame::Image(read_payload(payload)?)),
            _ => {}
        }
    }
    Ok(frames)
}

/// A v1 client has no image capability, so it skips that frame and keeps the grid.
pub fn decode_v1(input: &[u8]) -> Result<Vec<ServerFrame>, FrameError> {
    Ok(decode_all(input)?
        .into_iter()
        .filter(|frame| !matches!(frame, ServerFrame::Image(_)))
        .collect())
}

/// Debug view of a frame. The bytes on the wire stay CBOR.
pub fn dump(frame: &ServerFrame) -> String {
    match frame {
        ServerFrame::Snapshot(snapshot) => serde_json::to_string(snapshot).unwrap_or_default(),
        ServerFrame::GridDiff(diff) => serde_json::to_string(diff).unwrap_or_default(),
        ServerFrame::Image(image) => serde_json::json!({
            "pane": image.pane,
            "seq": image.seq,
            "len": image.bytes.len(),
        })
        .to_string(),
    }
}

fn read_payload<T: for<'de> Deserialize<'de>>(payload: &[u8]) -> Result<T, FrameError> {
    ciborium::from_reader(payload).map_err(|_| FrameError::Payload)
}
