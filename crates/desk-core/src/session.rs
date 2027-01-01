use crate::frame::{decode_all, ServerFrame, MAX_FRAME};
use crate::*;
use serde_json::{json, Value};
use server::Stream;
#[cfg(unix)]
use std::fs;
use std::{
    io::{BufRead, BufReader, Read, Result, Write},
    net::Shutdown,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

pub(crate) struct Rpc(BufReader<Stream>);
impl Rpc {
    pub(crate) fn connect(loc: &Location) -> Result<Self> {
        let stream = Stream::connect(&loc.control)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let rpc = Self(BufReader::new(stream));
        #[cfg(unix)]
        let mut rpc = rpc;
        #[cfg(unix)]
        if let Ok(account) = fs::read_to_string(loc.state.join("account")) {
            rpc.exchange(json!({"account":account.trim()}))?;
        }
        Ok(rpc)
    }
    fn exchange(&mut self, request: Value) -> Result<Value> {
        writeln!(self.0.get_mut(), "{request}")?;
        let mut line = String::new();
        if self.0.read_line(&mut line)? == 0 {
            return Err(Error::other("server closed"));
        }
        let reply: Value = serde_json::from_str(&line)?;
        if reply["error"]["data"] == "pane_origin" {
            return Err(Error::other(
                "views cannot attach from inside a ptyra pane. Run this from another terminal",
            ));
        }
        if let Some(err) = reply.get("error") {
            return Err(Error::other(
                err["message"]
                    .as_str()
                    .unwrap_or("request rejected")
                    .to_owned(),
            ));
        }
        Ok(reply)
    }
    pub(crate) fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        Ok(
            self.exchange(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))?
                ["result"]
                .take(),
        )
    }
    fn blocks(&mut self, pane: &str, query: &str) -> Result<Vec<Block>> {
        let list = self.call("block.list", json!({"pane":pane}))?;
        Ok(items(&list)
            .filter(|b| {
                query.is_empty()
                    || (b["fullscreen"] != true && text(&b["command_typed"]).contains(query))
            })
            .map(|b| Block {
                id: text(&b["id"]),
                pane: pane.into(),
                command: text(&b["command_typed"]),
                reported: (b["report_verified"] == true)
                    .then(|| text(&b["command_reported"]))
                    .filter(|line| !line.is_empty()),
                exit: b["exit_code"].as_i64(),
                duration_ms: b["duration_ms"].as_u64(),
                via: text(&b["via"]),
                principal: text(&b["principal"]),
                state: text(&b["state"]),
            })
            .collect())
    }
}

pub struct Session {
    pub server_version: Option<String>,
    location: Location,
    rpc: Mutex<Rpc>,
    client: String,
    token: String,
    grid: Arc<Mutex<Stream>>,
    frames: Stream,
    rx: Mutex<Option<Receiver<Update>>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.frames.shutdown(Shutdown::Both);
        let _ = self.grid.lock().unwrap().shutdown(Shutdown::Both);
    }
}
impl Session {
    pub fn complete(mut chat: Value) -> Result<String> {
        let timeout = if chat.get("subscription").is_some() {
            64
        } else {
            crate::chat::supply_key(&mut chat)?;
            25
        };
        let mut rpc = Rpc::connect(&location())?;
        rpc.0
            .get_mut()
            .set_read_timeout(Some(Duration::from_secs(timeout)))?;
        let result = rpc.call("model.complete", json!({"chat":chat}))?;
        result["reply"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| Error::other("Missing reply"))
    }

    pub fn cancel(id: &str) -> Result<()> {
        let mut rpc = Rpc::connect(&location())?;
        rpc.call("model.cancel", json!({"id": id}))?;
        Ok(())
    }

    pub fn attach(loc: &Location) -> Result<Self> {
        let mut rpc = Rpc::connect(loc)?;
        #[cfg(unix)]
        let pid = fs::canonicalize(loc.control.with_added_extension("pid"))?;
        #[cfg(unix)]
        let secret = fs::read_to_string(pid.with_file_name("view.secret"))?;
        #[cfg(unix)]
        let params = json!({"secret":secret});
        #[cfg(windows)]
        let params = json!({});
        let reply = rpc.call("view.attach", params)?;
        let client: String = serde_json::from_value(reply["id"].clone())?;
        let token: String = serde_json::from_value(reply["token"].clone())?;
        let (reader, proto, server_version) =
            server::grid(loc, json!({"view":client,"view_token":token}))?;
        if proto != server::PROTO {
            return Err(Error::other("grid protocol mismatch"));
        }
        reader.get_ref().set_read_timeout(None)?;
        let grid = Arc::new(Mutex::new(reader.get_ref().try_clone()?));
        let frames = Rpc::connect(loc)?;
        let (tx, rx) = mpsc::channel();
        let session = Self {
            server_version,
            location: loc.clone(),
            rpc: Mutex::new(rpc),
            client: client.clone(),
            token,
            grid: grid.clone(),
            frames: frames.0.get_ref().try_clone()?,
            rx: Mutex::new(Some(rx)),
        };
        let state = Arc::new(Mutex::new(Display::default()));
        let frame_socket = session.frames.try_clone()?;
        let display = state.clone();
        let output = tx.clone();
        thread::spawn(move || {
            if read_grid(reader, &grid, &display, &output).is_err() {
                let _ = frame_socket.shutdown(Shutdown::Both);
            }
        });
        thread::spawn(move || {
            if let Err(e) = read_frames(frames, client, &state, &tx) {
                let _ = tx.send(Update {
                    status: Some(Status {
                        server: "down".into(),
                        lease: None,
                        message: Some(e.to_string()),
                    }),
                    ..Update::default()
                });
            }
        });
        Ok(session)
    }
    /// Take the session's single update stream.
    pub fn updates(&self) -> Receiver<Update> {
        self.rx
            .lock()
            .unwrap()
            .take()
            .expect("updates already taken")
    }
    fn view(&self, method: &str, mut params: Value) -> Result<Value> {
        params["client"] = json!(self.client);
        params["token"] = json!(self.token);
        self.rpc.lock().unwrap().call(method, params)
    }
    pub fn show(&self, pane: &str) -> Result<()> {
        self.view("view.show", json!({"pane":pane}))?;
        Ok(())
    }
    pub fn focus(&self) -> Result<()> {
        self.view("view.focus", json!({}))?;
        Ok(())
    }
    pub fn scroll(&self, rows: u16, delta: i32) -> Result<Value> {
        let page = self.view(
            "view.scroll",
            json!({"rows": rows, "delta": delta, "styles": true}),
        )?;
        Ok(if rows == 0 { Value::Null } else { page })
    }
    pub fn wheel(&self, row: u16, col: u16, lines: i32) -> Result<()> {
        self.view("view.wheel", json!({"row":row,"col":col,"lines":lines}))?;
        Ok(())
    }
    pub fn mouse(&self, event: &Mouse) -> Result<()> {
        self.view("view.mouse", json!(event))?;
        Ok(())
    }
    pub fn send_keys(&self, keys: &str) -> Result<()> {
        self.view("view.input", json!({"keys":keys}))?;
        Ok(())
    }
    pub fn paste(&self, text: &str) -> Result<()> {
        self.view("view.input", json!({"paste":text}))?;
        Ok(())
    }
    pub fn answer(&self, id: &str, choice: &str) -> Result<()> {
        self.view("view.answer", json!({"id":id,"choice":choice}))?;
        Ok(())
    }
    pub fn resize(&self, rows: u16, cols: u16) -> Result<()> {
        writeln!(
            self.grid.lock().unwrap(),
            "{}",
            json!({"resize":{"rows":rows,"cols":cols}})
        )
    }
    pub fn guards(&self, save: Option<Value>) -> Result<Value> {
        match save {
            None => self.rpc.lock().unwrap().call("guard.get", json!({})),
            Some(guards) => self.view("guard.set", json!({ "guards": guards })),
        }
    }
    pub fn look(&self, save: Option<Value>) -> Result<Value> {
        match save {
            None => self.rpc.lock().unwrap().call("look.get", json!({})),
            Some(look) => self.view("look.set", json!({ "look": look })),
        }
    }
    pub fn rename(&self, kind: &str, id: &str, title: &str) -> Result<()> {
        let method = match kind {
            "workspace" => "workspace.rename",
            "tab" => "tab.rename",
            "pane" => "pane.rename",
            _ => return Err(Error::other("Invalid rename target")),
        };
        self.rpc
            .lock()
            .unwrap()
            .call(method, json!({(kind): id, "title": title}))?;
        Ok(())
    }
    pub fn extensions(&self) -> Result<Value> {
        self.rpc.lock().unwrap().call("extension.list", json!({}))
    }
    pub fn extension_events(&self, since: Option<u64>) -> Result<Value> {
        let params = match since {
            Some(since) => json!({"filter": "extensions", "since": since}),
            None => json!({"filter": "extensions"}),
        };
        self.rpc.lock().unwrap().call("events.subscribe", params)
    }
    /// The call for one change, to run off any lock: an install downloads for up to a
    /// minute, so it has its own connection and does not hold up this session's keys.
    pub fn extension(
        &self,
        action: &str,
        name: &str,
    ) -> Result<impl FnOnce() -> Result<()> + Send + 'static> {
        let method = match action {
            "install" => "extension.install",
            "uninstall" => "extension.uninstall",
            "enable" => "extension.enable",
            "disable" => "extension.disable",
            "reload" => "extension.reload",
            _ => return Err(Error::other("Invalid extension action")),
        };
        let loc = self.location.clone();
        let params = json!({"name": name, "client": self.client, "token": self.token});
        Ok(move || {
            let mut rpc = Rpc::connect(&loc)?;
            rpc.0
                .get_ref()
                .set_read_timeout(Some(Duration::from_secs(70)))?;
            rpc.call(method, params)?;
            Ok(())
        })
    }
    /// The latest complete reply, available only to a view (M67).
    pub fn pane_reply(&self, pane: &str) -> Result<String> {
        let reply = self.view("pane.reply", json!({"pane": pane}))?;
        Ok(reply["text"]
            .as_str()
            .ok_or_else(|| Error::other("Missing reply text"))?
            .to_string())
    }

    /// A view sets the one chat a pane talks to, or none (M65, M66).
    pub fn pane_remote(&self, pane: &str, to: Option<&str>) -> Result<()> {
        self.view("pane.remote", json!({"pane": pane, "to": to}))?;
        Ok(())
    }
    /// A person's Slack action (M66), to run off any lock like `telegram`.
    pub fn slack(
        &self,
        action: &str,
        mut params: Value,
    ) -> Result<impl FnOnce() -> Result<Value> + Send + 'static> {
        if params.is_null() {
            params = json!({});
        }
        if !params.is_object() {
            return Err(Error::other("Invalid Slack action"));
        }
        let method = match action {
            "status" | "connect" | "forget" => format!("slack.{action}"),
            _ => return Err(Error::other("Invalid Slack action")),
        };
        let loc = self.location.clone();
        params["client"] = json!(self.client);
        params["token"] = json!(self.token);
        Ok(move || {
            let mut rpc = Rpc::connect(&loc)?;
            rpc.0
                .get_ref()
                .set_read_timeout(Some(Duration::from_secs(65)))?;
            rpc.call(&method, params)
        })
    }
    /// A person's Telegram action (M65), to run off any lock like `github`.
    pub fn telegram(
        &self,
        action: &str,
        mut params: Value,
    ) -> Result<impl FnOnce() -> Result<Value> + Send + 'static> {
        if params.is_null() {
            params = json!({});
        }
        if !params.is_object() {
            return Err(Error::other("Invalid Telegram action"));
        }
        let method = match action {
            "status" | "connect" | "forget" => format!("telegram.{action}"),
            _ => return Err(Error::other("Invalid Telegram action")),
        };
        let loc = self.location.clone();
        params["client"] = json!(self.client);
        params["token"] = json!(self.token);
        Ok(move || {
            let mut rpc = Rpc::connect(&loc)?;
            rpc.0
                .get_ref()
                .set_read_timeout(Some(Duration::from_secs(65)))?;
            rpc.call(&method, params)
        })
    }
    /// A person's GitHub action (M56), to run off any lock like `extension`.
    pub fn github(
        &self,
        action: &str,
        mut params: Value,
    ) -> Result<impl FnOnce() -> Result<Value> + Send + 'static> {
        if !params.is_object() {
            return Err(Error::other("Invalid GitHub action"));
        }
        let method = format!("github.{action}");
        let loc = self.location.clone();
        params["client"] = json!(self.client);
        params["token"] = json!(self.token);
        Ok(move || {
            let mut rpc = Rpc::connect(&loc)?;
            rpc.0
                .get_ref()
                .set_read_timeout(Some(Duration::from_secs(65)))?;
            rpc.call(&method, params)
        })
    }
    pub fn create_tab(&self) -> Result<String> {
        let mut rpc = self.rpc.lock().unwrap();
        let tab = rpc.call("tab.create", json!({}))?;
        let pane = rpc.call("pane.create", json!({}))?;
        rpc.call("pane.move", json!({"pane":pane["id"],"tab":tab["id"]}))?;
        Ok(serde_json::from_value(pane["id"].clone())?)
    }
    pub fn search_blocks(&self, query: &str) -> Result<Vec<Block>> {
        let mut rpc = self.rpc.lock().unwrap();
        let frame = rpc.call("view.frame", json!({"client":self.client}))?;
        rpc.blocks(&text(&frame["shown"]), query)
    }
    /// The pane this view currently shows.
    pub fn shown(&self) -> Result<String> {
        let frame = self
            .rpc
            .lock()
            .unwrap()
            .call("view.frame", json!({"client":self.client}))?;
        Ok(text(&frame["shown"]))
    }
    /// Search `pane`'s blocks, even when this view shows another pane.
    pub fn search_pane(&self, pane: &str, query: &str) -> Result<Vec<Block>> {
        self.rpc.lock().unwrap().blocks(pane, query)
    }
    pub fn split(
        &self,
        pane: &str,
        direction: &str,
        ssh: Option<&str>,
        branch: Option<&str>,
        base: Option<&str>,
    ) -> Result<String> {
        let mut params = json!({"pane": pane, "direction": direction});
        if let Some(dest) = ssh {
            params["ssh"] = json!([dest]);
        }
        let reply = if let Some(branch) = branch {
            params["worktree"] = json!({"branch":branch,"base":base});
            let mut rpc = Rpc::connect(&self.location)?;
            rpc.0
                .get_mut()
                .set_read_timeout(Some(Duration::from_secs(65)))?;
            rpc.call("pane.split", params)?
        } else {
            self.rpc.lock().unwrap().call("pane.split", params)?
        };
        let id = text(&reply["id"]);
        if id.is_empty() {
            return Err(Error::other("pane.split returned no pane"));
        }
        Ok(id)
    }
    pub fn close_pane(&self, pane: &str) -> Result<()> {
        self.rpc
            .lock()
            .unwrap()
            .call("pane.close", json!({"pane": pane}))?;
        Ok(())
    }
    pub fn zoom(&self, pane: &str) -> Result<()> {
        self.rpc
            .lock()
            .unwrap()
            .call("pane.zoom", json!({"pane": pane}))?;
        Ok(())
    }
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}
fn chat_name(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}
fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
#[derive(Default)]
struct Display {
    screen: Option<Screen>,
    shown: String,
    cursor: Option<Cursor>,
}
impl Display {
    fn visible(&mut self) -> Option<Screen> {
        let s = self.screen.as_mut().filter(|s| s.pane == self.shown)?;
        s.cursor = self.cursor.clone();
        Some(s.clone())
    }
}
fn read_grid(
    mut reader: BufReader<Stream>,
    writer: &Mutex<Stream>,
    state: &Mutex<Display>,
    tx: &Sender<Update>,
) -> Result<()> {
    loop {
        let mut header = [0; 4];
        reader.read_exact(&mut header)?;
        let len = u32::from_le_bytes(header);
        if !(2..=MAX_FRAME).contains(&len) {
            return Err(Error::other("invalid grid frame length"));
        }
        let mut raw = header.to_vec();
        raw.resize(4 + len as usize, 0);
        reader.read_exact(&mut raw[4..])?;
        for frame in decode_all(&raw).map_err(|_| Error::other("invalid grid frame"))? {
            let mut display = state.lock().unwrap();
            let mut update = Update::default();
            let seq = match frame {
                ServerFrame::Snapshot(s) => {
                    display.screen = Some(Screen {
                        pane: s.pane,
                        seq: s.seq,
                        buffer: s.buffer,
                        rows: s
                            .rows
                            .into_iter()
                            .map(|r| r.into_iter().map(Cell::from).collect())
                            .collect(),
                        palette: s.palette,
                        cursor: None,
                    });
                    update.screen = display.visible();
                    s.seq
                }
                ServerFrame::GridDiff(d) => {
                    let cursor = display.cursor.clone();
                    let Some(s) = display
                        .screen
                        .as_mut()
                        .filter(|s| s.pane == d.pane && s.seq == d.base_seq)
                    else {
                        continue;
                    };
                    if d.rows.iter().any(|r| usize::from(r.y) >= s.rows.len()) {
                        continue;
                    }
                    let delta = ScreenRows {
                        seq: d.seq,
                        buffer: d.buffer,
                        rows: d
                            .rows
                            .into_iter()
                            .map(|row| ScreenRow {
                                y: row.y,
                                cells: row.cells.into_iter().map(Cell::from).collect(),
                            })
                            .collect(),
                        ..ScreenRows::new(s, cursor)
                    };
                    delta.apply(s);
                    if display.shown == d.pane {
                        update.screen_rows = Some(delta);
                    }
                    d.seq
                }
                ServerFrame::Image(_) => continue,
            };
            if (update.screen.is_some() || update.screen_rows.is_some()) && tx.send(update).is_err()
            {
                return Ok(());
            }
            drop(display);
            writeln!(writer.lock().unwrap(), "{}", json!({"ack":seq}))?;
        }
    }
}
fn read_frames(
    mut rpc: Rpc,
    client: String,
    state: &Mutex<Display>,
    tx: &Sender<Update>,
) -> Result<()> {
    let mut after = Value::Null;
    let mut shown = String::new();
    let mut since = Value::Null;
    loop {
        let mut frame = rpc.call("view.frame", json!({"client":client,"after":after}))?;
        let pane = text(&frame["shown"]);
        let events = rpc.call("events.subscribe", json!({"filter":"blocks","since":since}))?;
        let refresh = since.is_null() || pane != shown || items(&events["events"]).next().is_some();
        since = events["cursor"].clone();
        if !refresh && frame["version"] == after {
            continue;
        }
        after = frame["version"].take();
        let blocks = if refresh {
            Some(rpc.blocks(&pane, "")?)
        } else {
            None
        };
        let mut agents = vec![];
        for p in items(&frame["tree"]) {
            for a in items(&p["occupants"]) {
                agents.push(Agent {
                    pane: text(&p["id"]),
                    name: text(&a["name"]),
                    state: a["state"].as_str().unwrap_or("unknown").into(),
                });
            }
        }
        let mut tree: Vec<TreeNode> = vec![];
        for t in items(&frame["layout"]["tabs"]) {
            let workspace = text(&t["workspace"]);
            let mut panes = vec![];
            for p in items(&frame["layout"]["panes"]).filter(|p| p["tab"] == t["id"]) {
                let id = text(&p["id"]);
                let Some(info) = items(&frame["panes"]).find(|i| i["id"] == id) else {
                    continue;
                };
                let occupant = agents.iter().find(|a| a.pane == id);
                let reported = items(&frame["tree"])
                    .find(|row| row["id"] == id)
                    .and_then(|row| {
                        let agent = row.get("agent")?;
                        if agent.is_null() {
                            return None;
                        }
                        let name = text(&agent["name"]);
                        if name.is_empty() {
                            return None;
                        }
                        Some(ReportedAgent {
                            name,
                            state: agent["state"].as_str().unwrap_or("unknown").into(),
                        })
                    });
                let reply =
                    items(&frame["tree"]).any(|row| row["id"] == id && row["reply"] == true);
                panes.push(Pane {
                    title: p["title"].as_str().map(str::to_owned),
                    id,
                    cwd: info["cwd"].as_str().map(str::to_owned),
                    occupant: occupant.map(|a| a.name.clone()),
                    state: occupant.map(|a| a.state.clone()),
                    agent: reported,
                    zoomed: p["zoomed"].as_bool(),
                    host: p["host"].as_str().map(str::to_owned),
                    branch: p["branch"].as_str().map(str::to_owned),
                    worktree: p["worktree"].as_str().map(str::to_owned),
                    ssh: p["ssh"].as_str().map(str::to_owned),
                    remote: chat_name(&p["remote"]),
                    from_chat: p["from_chat"].as_bool().unwrap_or(false),
                    reply,
                    labels: serde_json::from_value(p["labels"].clone()).unwrap_or_default(),
                });
            }
            let tiles = t
                .get("tiles")
                .filter(|tiles| !tiles.is_null())
                .and_then(|tiles| serde_json::from_value(tiles.clone()).ok());
            let tab = Tab {
                id: text(&t["id"]),
                title: t["title"]
                    .as_str()
                    .unwrap_or_else(|| t["id"].as_str().unwrap_or_default())
                    .into(),
                panes,
                tiles,
            };
            if let Some(node) = tree.iter_mut().find(|n| n.workspace == workspace) {
                node.tabs.push(tab)
            } else {
                tree.push(TreeNode {
                    name: t["workspace_name"].as_str().map(str::to_owned),
                    workspace,
                    tabs: vec![tab],
                })
            }
        }
        let mut display = state.lock().unwrap();
        let cursor = serde_json::from_value(frame["cursor"].take())?;
        let changed = shown != pane;
        let screen_rows = display
            .screen
            .as_ref()
            .filter(|s| !changed && s.pane == pane && display.cursor != cursor)
            .map(|s| ScreenRows::new(s, cursor.clone()));
        shown = pane.clone();
        display.shown = pane.clone();
        display.cursor = cursor;
        let update = Update {
            shown: Some(pane),
            screen_rows,
            screen: if changed { display.visible() } else { None },
            tree: Some(tree),
            agents: Some(agents),
            asks: Some(serde_json::from_value(frame["asks"].take())?),
            blocks,
            status: Some(Status {
                lease: frame["lease"].as_str().map(str::to_owned),
                server: "running".into(),
                message: None,
            }),
            secret: frame["secret"].as_bool(),
            scrollback_rows: frame["scrollback_rows"].as_u64(),
            wheel: frame["wheel"].as_bool(),
            mouse: frame["mouse"].as_bool(),
            editor: frame["status"].as_str().and_then(editor_from_status),
        };
        if tx.send(update).is_err() {
            return Ok(());
        }
    }
}
