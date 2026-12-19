//! Agent reports (M44): `ESC ] 7701 ; token ; name ; state` ended by BEL or ST.
//! Every such sequence is taken out of pane output, whatever its token.

/// Body bytes after `ESC ]` one sequence may hold. A longer one is dropped.
pub const REPORT_CAP: usize = 256;

const PREFIX: &[u8] = b"7701;";

/// Output split around report sequences. Text goes on to the emulator and the log.
pub enum Part {
    Text(Vec<u8>),
    Report(Vec<u8>),
}

#[derive(Default, Clone, Copy)]
enum Scan {
    #[default]
    Ground,
    Esc,
    /// After `ESC ]`, matching `7701;`.
    Osc(usize),
    /// Inside OSC 7701, collecting the body after `7701;`.
    Body,
    /// ESC inside OSC 7701, waiting for `\`.
    BodyEsc,
    /// Another OSC: copy through BEL or ST.
    Other,
    OtherEsc,
}

/// Byte scanner that holds a split sequence across reads.
#[derive(Default)]
pub struct Splitter {
    scan: Scan,
    body: Vec<u8>,
    over: bool,
    held: Vec<u8>,
}

impl Splitter {
    pub fn scan(&mut self, bytes: &[u8]) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut text = Vec::new();
        for &byte in bytes {
            self.step(byte, &mut text, &mut parts);
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        parts
    }

    fn step(&mut self, byte: u8, text: &mut Vec<u8>, parts: &mut Vec<Part>) {
        match self.scan {
            Scan::Ground => {
                if byte == 0x1b {
                    self.held.clear();
                    self.held.push(0x1b);
                    self.scan = Scan::Esc;
                } else {
                    text.push(byte);
                }
            }
            Scan::Esc => {
                if byte == b']' {
                    self.held.push(b']');
                    self.scan = Scan::Osc(0);
                } else if byte == 0x1b {
                    text.push(0x1b);
                    self.held.clear();
                    self.held.push(0x1b);
                } else {
                    text.push(0x1b);
                    text.push(byte);
                    self.held.clear();
                    self.scan = Scan::Ground;
                }
            }
            Scan::Osc(matched) => {
                if matched < PREFIX.len() && byte == PREFIX[matched] {
                    self.held.push(byte);
                    if matched + 1 == PREFIX.len() {
                        self.body.clear();
                        self.over = false;
                        self.scan = Scan::Body;
                    } else {
                        self.scan = Scan::Osc(matched + 1);
                    }
                } else {
                    text.extend_from_slice(&self.held);
                    self.held.clear();
                    self.scan = Scan::Other;
                    self.step_other(byte, text);
                }
            }
            Scan::Body => {
                if byte == 0x07 {
                    self.finish_body(parts);
                } else if byte == 0x1b {
                    self.scan = Scan::BodyEsc;
                } else {
                    self.push_body(byte);
                }
            }
            Scan::BodyEsc => {
                if byte == b'\\' {
                    self.finish_body(parts);
                } else {
                    // ESC that is not ST drops the report. Rescan this byte.
                    self.body.clear();
                    self.held.clear();
                    self.scan = Scan::Ground;
                    self.step(byte, text, parts);
                }
            }
            Scan::Other => self.step_other(byte, text),
            Scan::OtherEsc => {
                text.push(byte);
                if byte == b'\\' {
                    self.scan = Scan::Ground;
                } else if byte == 0x1b {
                    self.scan = Scan::OtherEsc;
                } else {
                    self.scan = Scan::Other;
                }
            }
        }
    }

    fn step_other(&mut self, byte: u8, text: &mut Vec<u8>) {
        text.push(byte);
        if byte == 0x07 {
            self.scan = Scan::Ground;
        } else if byte == 0x1b {
            self.scan = Scan::OtherEsc;
        }
    }

    fn push_body(&mut self, byte: u8) {
        if self.body.len() + PREFIX.len() >= REPORT_CAP {
            self.over = true;
        } else {
            self.body.push(byte);
        }
    }

    fn finish_body(&mut self, parts: &mut Vec<Part>) {
        if !self.over {
            parts.push(Part::Report(std::mem::take(&mut self.body)));
        } else {
            self.body.clear();
        }
        self.held.clear();
        self.scan = Scan::Ground;
    }
}

/// Text with every OSC 7701 sequence removed.
pub fn strip(bytes: &[u8]) -> Vec<u8> {
    let mut splitter = Splitter::default();
    let mut out = Vec::new();
    for part in splitter.scan(bytes) {
        if let Part::Text(text) = part {
            out.extend(text);
        }
    }
    out
}

/// `token`, `name`, and `state` from a report body, if the three fields are present.
pub fn parse(body: &[u8]) -> Option<(&str, &str, &str)> {
    let text = std::str::from_utf8(body).ok()?;
    let mut parts = text.split(';');
    let token = parts.next()?;
    let name = parts.next()?;
    let state = parts.next()?;
    if parts.next().is_some() || token.is_empty() {
        return None;
    }
    Some((token, name, state))
}

pub fn valid_state(state: &str) -> bool {
    matches!(state, "working" | "idle" | "blocked" | "done" | "clear")
}
