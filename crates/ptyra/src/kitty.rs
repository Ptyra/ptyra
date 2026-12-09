//! Kitty graphics (M30): `ESC _ G <keys> ; <base64> ESC \` with direct transmission only.
//! Images live in a capped side table beside the grid. They are never cells.

use std::sync::Arc;

use crate::frame::IMAGE_CAP;

/// Decoded bytes one pane's table may hold. The oldest image goes first.
pub const PANE_CAP: usize = 8 * 1024 * 1024;
/// Base64 of one capped image plus its keys. A longer command is dropped unread.
const APC_CAP: usize = IMAGE_CAP / 3 * 4 + 4096;

/// One transmitted image and the cell it was placed at.
#[derive(Debug, Clone)]
pub struct Image {
    pub id: u32,
    pub seq: u64,
    pub row: u16,
    pub col: u16,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub bytes: Arc<Vec<u8>>,
}

/// Output split around our commands. Text goes to the emulator unchanged.
pub enum Part {
    Text(Vec<u8>),
    Command(Vec<u8>),
}

#[derive(Default)]
enum Scan {
    #[default]
    Ground,
    Esc,
    EscApc,
    Apc,
    ApcEsc,
}

struct Stored {
    image: Image,
    /// The emulator's scroll count when the image was placed.
    scrolls: u64,
}

struct Pending {
    keys: Keys,
    data: Vec<u8>,
    refused: bool,
}

#[derive(Default, Clone)]
struct Keys {
    action: u8,
    medium: u8,
    delete: u8,
    more: bool,
    id: Option<u32>,
    format: u32,
    width: u32,
    height: u32,
}

#[derive(Default)]
pub struct Graphics {
    scan: Scan,
    apc: Vec<u8>,
    apc_over: bool,
    /// The last bytes of text, so a clear split across reads is still seen.
    tail: Vec<u8>,
    pending: Option<Pending>,
    table: Vec<Stored>,
    next_seq: u64,
    next_auto: u32,
}

impl Graphics {
    /// Splits output into emulator text and our `APC G` commands, across chunk boundaries.
    pub fn scan(&mut self, bytes: &[u8]) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut text = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            // Plain text and image payloads are copied in runs up to the next ESC.
            let end = bytes[at..]
                .iter()
                .position(|&byte| byte == 0x1b)
                .map_or(bytes.len(), |end| at + end);
            match self.scan {
                Scan::Ground => {
                    text.extend_from_slice(&bytes[at..end]);
                    self.scan = Scan::Esc;
                    at = end + 1;
                    if at > bytes.len() {
                        self.scan = Scan::Ground;
                    }
                    continue;
                }
                Scan::Apc => {
                    let take = (end - at).min(APC_CAP.saturating_sub(self.apc.len()));
                    self.apc.extend_from_slice(&bytes[at..at + take]);
                    self.apc_over |= take < end - at;
                    self.scan = Scan::ApcEsc;
                    at = end + 1;
                    if at > bytes.len() {
                        self.scan = Scan::Apc;
                    }
                    continue;
                }
                _ => {}
            }
            let byte = bytes[at];
            at += 1;
            match self.scan {
                Scan::Ground | Scan::Apc => unreachable!("copied as runs above"),
                Scan::Esc => self.after_esc(byte, &mut text),
                Scan::EscApc if byte == b'G' => {
                    self.scan = Scan::Apc;
                    self.apc.clear();
                    self.apc_over = false;
                }
                Scan::EscApc => {
                    // Another APC: the emulator ignores it as before.
                    text.extend([0x1b, b'_', byte]);
                    self.scan = Scan::Ground;
                }
                Scan::ApcEsc => {
                    self.scan = Scan::Ground;
                    if byte == b'\\' && !self.apc_over {
                        if !text.is_empty() {
                            parts.push(Part::Text(std::mem::take(&mut text)));
                        }
                        parts.push(Part::Command(std::mem::take(&mut self.apc)));
                    } else if byte != b'\\' {
                        // ESC inside the string ends it. The command is dropped.
                        self.after_esc(byte, &mut text);
                    }
                }
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        parts
    }

    /// The byte after an ESC. A held ESC is released to the emulator unless `_` follows.
    fn after_esc(&mut self, byte: u8, text: &mut Vec<u8>) {
        self.scan = match byte {
            b'_' => Scan::EscApc,
            0x1b => {
                text.push(0x1b);
                Scan::Esc
            }
            _ => {
                text.extend([0x1b, byte]);
                Scan::Ground
            }
        };
    }

    /// Text reached the emulator. A clear empties the table, and scrolled-off images leave.
    pub fn note_text(&mut self, text: &[u8], scrolls: u64, rows: u16) {
        let mut seen = std::mem::take(&mut self.tail);
        let from = seen.len();
        seen.extend_from_slice(text);
        let cleared = [&b"\x1b[2J"[..], b"\x1b[3J", b"\x1bc"].iter().any(|clear| {
            seen.windows(clear.len())
                .enumerate()
                .any(|(at, window)| at + clear.len() > from && window == *clear)
        });
        if cleared {
            self.table.clear();
        }
        let keep = seen.len().saturating_sub(3);
        self.tail = seen.split_off(keep);
        self.table
            .retain(|stored| row_now(stored, scrolls, rows).is_some());
    }

    /// Applies one `APC G` command at the cursor cell.
    pub fn apply(&mut self, command: &[u8], row: u16, col: u16, scrolls: u64) {
        let (control, payload) = match command.iter().position(|&byte| byte == b';') {
            Some(at) => (&command[..at], &command[at + 1..]),
            None => (command, &[][..]),
        };
        let keys = parse_keys(control);
        if let Some(pending) = &mut self.pending {
            if pending.data.len() + payload.len() > APC_CAP {
                pending.refused = true;
            } else {
                pending.data.extend_from_slice(payload);
            }
            if !keys.more {
                let pending = self.pending.take().expect("pending");
                self.finish(pending, row, col, scrolls);
            }
            return;
        }
        match keys.action {
            b'd' => match (keys.delete, keys.id) {
                (b'i' | b'I', Some(id)) => self.table.retain(|stored| stored.image.id != id),
                // ponytail: positional deletes free every image, which never holds more memory.
                _ => self.table.clear(),
            },
            b't' | b'T' => {
                let pending = Pending {
                    refused: keys.medium != b'd',
                    data: payload.to_vec(),
                    keys,
                };
                if pending.keys.more {
                    self.pending = Some(pending);
                } else {
                    self.finish(pending, row, col, scrolls);
                }
            }
            // ponytail: no reply to a=q and no a=p placement of an earlier image.
            _ => {}
        }
    }

    fn finish(&mut self, pending: Pending, row: u16, col: u16, scrolls: u64) {
        if pending.refused {
            return;
        }
        let Some(bytes) = crate::base64_decode(&pending.data) else {
            return;
        };
        if bytes.is_empty() || bytes.len() > IMAGE_CAP {
            return;
        }
        let keys = pending.keys;
        let id = keys.id.unwrap_or_else(|| {
            self.next_auto = self.next_auto.wrapping_add(1);
            u32::MAX - self.next_auto
        });
        self.table.retain(|stored| stored.image.id != id);
        let mut total: usize = self.table.iter().map(|s| s.image.bytes.len()).sum();
        while total + bytes.len() > PANE_CAP && !self.table.is_empty() {
            total -= self.table.remove(0).image.bytes.len();
        }
        self.next_seq += 1;
        self.table.push(Stored {
            image: Image {
                id,
                seq: self.next_seq,
                row,
                col,
                format: keys.format,
                width: keys.width,
                height: keys.height,
                bytes: Arc::new(bytes),
            },
            scrolls,
        });
    }

    /// The table, each image at its current row.
    pub fn images(&self, scrolls: u64, rows: u16) -> Vec<Image> {
        self.table
            .iter()
            .filter_map(|stored| {
                let row = row_now(stored, scrolls, rows)?;
                Some(Image {
                    row,
                    ..stored.image.clone()
                })
            })
            .collect()
    }
}

fn row_now(stored: &Stored, scrolls: u64, rows: u16) -> Option<u16> {
    let moved = scrolls.saturating_sub(stored.scrolls);
    let row = u64::from(stored.image.row).checked_sub(moved)?;
    u16::try_from(row).ok().filter(|row| *row < rows)
}

fn parse_keys(control: &[u8]) -> Keys {
    let mut keys = Keys {
        action: b't',
        medium: b'd',
        format: 32,
        ..Keys::default()
    };
    for pair in control.split(|&byte| byte == b',') {
        let [key, b'=', value @ ..] = pair else {
            continue;
        };
        let number = || std::str::from_utf8(value).ok()?.parse::<u32>().ok();
        match key {
            b'a' => keys.action = value.first().copied().unwrap_or(b't'),
            b't' => keys.medium = value.first().copied().unwrap_or(b'd'),
            b'd' => keys.delete = value.first().copied().unwrap_or(b'a'),
            b'm' => keys.more = value == b"1",
            b'i' => keys.id = number(),
            b'f' => keys.format = number().unwrap_or(32),
            b's' => keys.width = number().unwrap_or(0),
            b'v' => keys.height = number().unwrap_or(0),
            _ => {}
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_rfc_vectors() {
        let cases = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (raw, encoded) in cases {
            assert_eq!(crate::base64(raw.as_bytes()), encoded);
        }
    }

    #[test]
    fn decode_undoes_the_encoder() {
        for raw in ["", "f", "fo", "foo", "foob", "fooba", "foobar"] {
            let encoded = crate::base64(raw.as_bytes());
            assert_eq!(
                crate::base64_decode(encoded.as_bytes()).unwrap(),
                raw.as_bytes()
            );
        }
        assert!(crate::base64_decode(b"a*b").is_none());
    }
}
