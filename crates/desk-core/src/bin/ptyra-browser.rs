use desk_core::{find_or_start, location, Session, Start};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    env,
    io::{self, BufRead, Error, Result, Write},
    thread,
};

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "camelCase")]
enum Command {
    Rename {
        kind: String,
        id: String,
        title: String,
    },
    Borders {
        save: Option<desk_core::Borders>,
    },
    OpenTile,
    CloseTile,
    Focus,
    Scroll {
        rows: u16,
        delta: i32,
    },
    SendKeys {
        keys: String,
    },
    Paste {
        text: String,
    },
    Answer {
        id: String,
        choice: String,
    },
    Resize {
        rows: u16,
        cols: u16,
    },
    Split {
        direction: String,
        ssh: Option<String>,
        branch: Option<String>,
    },
    ClosePane,
    Zoom,
    CreateTab,
    SearchBlocks {
        query: String,
    },
}

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    pane: String,
    #[serde(flatten)]
    command: Command,
}

fn emit(message: Value) -> Result<()> {
    writeln!(io::stdout().lock(), "{message}")
}

type Tiles = HashMap<String, Session>;

fn open(tiles: &mut Tiles, target: Option<&str>) -> Result<()> {
    let session = Session::attach(&location())?;
    let pane = if let Some(id) = target {
        session.show(id)?;
        id.to_owned()
    } else {
        session.shown()?
    };
    let updates = session.updates();
    tiles.insert(pane.clone(), session);
    thread::spawn(move || {
        for mut update in updates {
            if update.shown.as_ref().is_some_and(|id| id != &pane)
                || update.screen.as_ref().is_some_and(|s| s.pane != pane)
                || update.screen_rows.as_ref().is_some_and(|s| s.pane != pane)
            {
                // A closed pane falls back to the primary view. Only forward the new layout.
                let Some(tree) = update.tree.take() else {
                    continue;
                };
                update = desk_core::Update {
                    tree: Some(tree),
                    ..Default::default()
                };
            }
            let mut value = json!(update);
            value["pane"] = json!(pane);
            if emit(json!({"update":value})).is_err() {
                break;
            }
        }
    });
    Ok(())
}

fn run(tiles: &mut Tiles, Request { pane, command }: Request) -> Result<Value> {
    use Command::*;
    match command {
        Rename { kind, id, title } => {
            tiles
                .values()
                .next()
                .ok_or_else(|| Error::other("no session"))?
                .rename(&kind, &id, &title)?;
            return Ok(Value::Null);
        }
        Borders { save } => return Ok(json!(location().borders(save)?)),
        CloseTile => {
            tiles.remove(&pane);
            return Ok(Value::Null);
        }
        CreateTab => {
            let id = tiles
                .values()
                .next()
                .ok_or_else(|| Error::other("no session"))?
                .create_tab()?;
            open(tiles, Some(&id))?;
            return Ok(json!(id));
        }
        Focus | OpenTile if !tiles.contains_key(&pane) => open(tiles, Some(&pane))?,
        _ => {}
    }
    let session = tiles
        .get(&pane)
        .ok_or_else(|| Error::other("tile closed"))?;
    match command {
        OpenTile => (),
        Focus => session.focus()?,
        Scroll { rows, delta } => return session.scroll(rows, delta),
        SendKeys { keys } => session.send_keys(&keys)?,
        Paste { text } => session.paste(&text)?,
        Answer { id, choice } => session.answer(&id, &choice)?,
        Resize { rows, cols } => session.resize(rows, cols)?,
        Split {
            direction,
            ssh,
            branch,
        } => {
            return session
                .split(&pane, &direction, ssh.as_deref(), branch.as_deref())
                .map(Value::String)
        }
        ClosePane => session.close_pane(&pane)?,
        Zoom => session.zoom(&pane)?,
        SearchBlocks { query } => return Ok(json!(session.search_pane(&pane, &query)?)),
        CloseTile | CreateTab | Rename { .. } | Borders { .. } => unreachable!(),
    }
    Ok(Value::Null)
}

fn main() -> Result<()> {
    let binary = env::current_exe()?.with_file_name("ptyra");
    match find_or_start(&location(), &binary)? {
        Start::Attached | Start::Started => (),
        other => return Err(Error::other(format!("{other:?}"))),
    }
    let mut tiles = Tiles::new();
    open(&mut tiles, None)?;
    let mut stream = desk_core::Notifications::open(&location())?;
    thread::spawn(move || loop {
        thread::sleep(std::time::Duration::from_millis(500));
        let Ok(notes) = stream.poll() else { break };
        for note in notes {
            if emit(json!({"notification":note})).is_err() {
                return;
            }
        }
    });
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?)?;
        if request["method"] == "complete"
            || request["method"] == "chatAction"
            || request["method"] == "cancel"
        {
            thread::spawn(move || {
                let id = &request["completion"];
                let result = if request["method"] == "complete" {
                    Session::complete(request["chat"].clone()).map(Value::String)
                } else if request["method"] == "cancel" {
                    Session::cancel(request["id"].as_str().unwrap_or("")).map(|_| Value::Null)
                } else {
                    serde_json::from_value(request["action"].clone())
                        .map_err(Error::other)
                        .and_then(desk_core::chat_action)
                };
                let response = match result {
                    Ok(reply) => json!({"completion":id,"result":reply}),
                    Err(_) => json!({"completion":id,"error":"Provider request failed"}),
                };
                let _ = emit(response);
            });
            continue;
        }
        let req = serde_json::from_value(request)?;
        emit(match run(&mut tiles, req) {
            Ok(result) => json!({"result":result}),
            Err(e) => json!({"error":e.to_string()}),
        })?;
    }
    Ok(())
}
