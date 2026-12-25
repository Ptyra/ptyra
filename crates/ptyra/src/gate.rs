//! One input lease and one size owner. A second client does not resize the PTY
//! or move anyone else's keyboard.

const PROTO: u32 = 1;
const KNOWN: &[&str] = &["input", "paste", "resize", "focus"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Native,
    Control,
}

struct Client {
    id: String,
    kind: Kind,
    attached: bool,
    view: Option<String>,
    keyboard: Option<String>,
    enabled: Vec<String>,
}

pub struct Gate {
    rows: u16,
    cols: u16,
    line_limit: usize,
    lease: Option<String>,
    size_owner: Option<String>,
    running: bool,
    other_panes_running: bool,
    restarted: bool,
    bracketed: bool,
    clients: Vec<Client>,
}

impl Gate {
    pub fn new(rows: u16, cols: u16) -> Self {
        Self {
            rows,
            cols,
            line_limit: 4096,
            lease: None,
            size_owner: None,
            running: true,
            other_panes_running: true,
            restarted: false,
            bracketed: false,
            clients: Vec::new(),
        }
    }

    pub fn line_limit(mut self, limit: usize) -> Self {
        self.line_limit = limit;
        self
    }

    pub fn size(&self) -> (u16, u16) {
        (self.rows, self.cols)
    }

    pub fn size_owner(&self) -> Option<&str> {
        self.size_owner.as_deref()
    }

    pub fn lease(&self) -> Option<&str> {
        self.lease.as_deref()
    }

    pub fn max_line(&self) -> usize {
        self.line_limit
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn other_panes_running(&self) -> bool {
        self.other_panes_running
    }

    pub fn restarted(&self) -> bool {
        self.restarted
    }

    pub fn keyboard(&self, id: &str) -> Option<&str> {
        self.clients
            .iter()
            .find(|client| client.id == id)
            .and_then(|client| client.keyboard.as_deref())
    }

    pub fn enabled(&self, id: &str) -> &[String] {
        self.clients
            .iter()
            .find(|client| client.id == id)
            .map(|client| client.enabled.as_slice())
            .unwrap_or(&[])
    }

    /// Attaching records the client. It does not take the size owner and it
    /// does not change the PTY size, even when the client is smaller.
    pub fn attach(&mut self, id: &str, kind: Kind, _rows: u16, _cols: u16) {
        if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
            client.attached = true;
            client.kind = kind;
            return;
        }
        self.clients.push(Client {
            id: id.to_string(),
            kind,
            attached: true,
            view: None,
            keyboard: None,
            enabled: Vec::new(),
        });
    }

    pub fn focus_native(&mut self, id: &str) -> Result<(), &'static str> {
        let client = self
            .clients
            .iter()
            .find(|client| client.id == id)
            .ok_or("Rejected")?;
        if !client.attached || client.kind != Kind::Native {
            return Err("Rejected");
        }
        self.size_owner = Some(id.to_string());
        Ok(())
    }

    pub fn resize(&mut self, id: &str, rows: u16, cols: u16) -> Result<(), &'static str> {
        let client = self
            .clients
            .iter()
            .find(|client| client.id == id)
            .ok_or("Rejected")?;
        if !client.attached || client.kind != Kind::Native || self.size_owner.as_deref() != Some(id)
        {
            return Err("Rejected");
        }
        self.rows = rows;
        self.cols = cols;
        Ok(())
    }

    pub fn can_write(&self, id: &str) -> bool {
        match self.lease.as_deref() {
            Some(holder) => holder == id,
            None => self.size_owner.as_deref() == Some(id) && self.attached(id),
        }
    }

    pub fn input(&mut self, id: &str, text: &str) -> Result<Vec<u8>, &'static str> {
        if !self.can_write(id) {
            return Err("Busy");
        }
        Ok(text.as_bytes().to_vec())
    }

    pub fn key(&mut self, id: &str, text: &str) -> Result<Vec<u8>, &'static str> {
        self.input(id, text)
    }

    pub fn acquire(&mut self, id: &str) -> Result<(), &'static str> {
        if !self
            .clients
            .iter()
            .any(|client| client.id == id && client.attached)
        {
            return Err("Rejected");
        }
        if self.lease.as_deref().is_some_and(|holder| holder != id) {
            return Err("Busy");
        }
        self.lease = Some(id.to_string());
        Ok(())
    }

    pub fn release(&mut self, id: &str) -> Result<(), &'static str> {
        if self.lease.as_deref() != Some(id) {
            return Err("Rejected");
        }
        self.lease = None;
        Ok(())
    }

    pub fn submit(&mut self, id: &str, command: &str) -> Result<Vec<u8>, &'static str> {
        if command.len() > self.line_limit {
            return Err("Rejected");
        }
        self.acquire(id)?;
        let mut bytes = command.as_bytes().to_vec();
        bytes.push(b'\n');
        Ok(bytes)
    }

    pub fn paste(&mut self, id: &str, text: &str) -> Result<Vec<u8>, &'static str> {
        if !self.can_write(id) {
            return Err("Busy");
        }
        if !self.bracketed {
            return Ok(text.as_bytes().to_vec());
        }
        let mut bytes = b"\x1b[200~".to_vec();
        // An escape in the text could end the paste early and turn the rest into typing.
        bytes.extend(text.bytes().filter(|&byte| byte != 0x1b));
        bytes.extend_from_slice(b"\x1b[201~");
        Ok(bytes)
    }

    pub fn set_bracketed(&mut self, on: bool) {
        self.bracketed = on;
    }

    /// Moves this client's view. Success means the view changed. Other clients
    /// keep their keyboards. A notification uses this same call.
    pub fn focus(&mut self, id: &str, pane: &str) -> Result<(), &'static str> {
        if pane != "pane" && pane != "other" {
            return Err("Rejected");
        }
        let client = self
            .clients
            .iter_mut()
            .find(|client| client.id == id && client.attached)
            .ok_or("Rejected")?;
        if client.view.as_deref() == Some(pane) {
            return Err("Rejected");
        }
        client.view = Some(pane.to_string());
        client.keyboard = Some(pane.to_string());
        Ok(())
    }

    pub fn hello(
        &mut self,
        id: &str,
        proto: u32,
        caps: &[&str],
    ) -> Result<Vec<String>, &'static str> {
        let client = self
            .clients
            .iter_mut()
            .find(|client| client.id == id)
            .ok_or("Rejected")?;
        if proto != PROTO {
            client.enabled.clear();
            return Err("ProtocolMismatch");
        }
        client.enabled = caps
            .iter()
            .filter(|cap| KNOWN.contains(cap))
            .map(|cap| (*cap).to_string())
            .collect();
        Ok(client.enabled.clone())
    }

    pub fn disconnect(&mut self, id: &str) {
        if let Some(client) = self.clients.iter_mut().find(|client| client.id == id) {
            client.attached = false;
            client.keyboard = None;
        }
        if self.lease.as_deref() == Some(id) {
            self.lease = None;
        }
        if self.size_owner.as_deref() == Some(id) {
            self.size_owner = None;
        }
    }

    fn attached(&self, id: &str) -> bool {
        self.clients
            .iter()
            .any(|client| client.id == id && client.attached)
    }
}
