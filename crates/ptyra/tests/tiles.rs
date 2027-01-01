//! M42: the server owns each tab's tiles, up to two columns and two rows.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ptyra::{Bus, Layout};
use serde_json::{json, Value};

fn call(bus: &mut Bus, method: &str, params: Value) -> Value {
    let request = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
    let (out, _) = bus.call(&request.to_string(), false, false);
    serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}"))
}

fn result(bus: &mut Bus, method: &str, params: Value) -> Value {
    let reply = call(bus, method, params);
    assert!(reply.get("error").is_none(), "{reply}");
    reply["result"].clone()
}

fn error_of(bus: &mut Bus, method: &str, params: Value) -> String {
    let reply = call(bus, method, params);
    reply["error"]["message"].as_str().unwrap_or("").to_string()
}

fn listed(bus: &mut Bus) -> Vec<Value> {
    result(bus, "pane.list", json!({}))
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn pane_ids(bus: &mut Bus) -> Vec<String> {
    listed(bus)
        .iter()
        .filter_map(|pane| pane["id"].as_str().map(str::to_string))
        .collect()
}

fn tab_of(bus: &mut Bus, pane: &str) -> String {
    listed(bus)
        .into_iter()
        .find(|item| item["id"].as_str() == Some(pane))
        .and_then(|item| item["tab"].as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("tab of {pane}"))
}

/// The tab's `tiles` from `pane.list`. A tab with no open tiled pane is null.
fn tiles(bus: &mut Bus, tab: &str) -> Value {
    listed(bus)
        .into_iter()
        .find(|pane| pane["tab"].as_str() == Some(tab))
        .map(|pane| pane["tiles"].clone())
        .unwrap_or(Value::Null)
}

fn split(bus: &mut Bus, pane: &str, direction: &str) -> String {
    result(
        bus,
        "pane.split",
        json!({"pane": pane, "direction": direction}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn groups_of(tiles: &Value) -> Value {
    tiles["groups"].clone()
}

#[test]
fn splits_tile_up_to_two_by_two() {
    let mut bus = Bus::open();
    let p1 = bus.primary().to_string();
    let tab = tab_of(&mut bus, &p1);

    let p2 = split(&mut bus, &p1, "right");
    assert_eq!(
        tiles(&mut bus, &tab),
        json!({"dir":"right","groups":[[p1],[p2]]})
    );

    let p3 = split(&mut bus, &p1, "below");
    assert_eq!(
        tiles(&mut bus, &tab),
        json!({"dir":"right","groups":[[p1, p3],[p2]]})
    );

    let p4 = split(&mut bus, &p2, "below");
    assert_eq!(
        tiles(&mut bus, &tab),
        json!({"dir":"right","groups":[[p1, p3],[p2, p4]]})
    );
    assert_eq!(bus.keyboard(), Some(p1.as_str()));

    let mut stacked = Bus::open();
    let a = stacked.primary().to_string();
    let tab = tab_of(&mut stacked, &a);
    let b = split(&mut stacked, &a, "below");
    assert_eq!(tiles(&mut stacked, &tab)["dir"], "below");
    assert_eq!(groups_of(&tiles(&mut stacked, &tab)), json!([[a], [b]]));
}

#[test]
fn split_past_two_by_two_is_rejected_without_a_shell() {
    let mut bus = Bus::open();
    let p1 = bus.primary().to_string();
    let tab = tab_of(&mut bus, &p1);
    let p2 = split(&mut bus, &p1, "right");

    let before_ids = pane_ids(&mut bus);
    let before_tiles = tiles(&mut bus, &tab);
    assert_eq!(
        error_of(
            &mut bus,
            "pane.split",
            json!({"pane": p1, "direction": "right"})
        ),
        "Rejected"
    );
    assert_eq!(pane_ids(&mut bus), before_ids);
    assert_eq!(tiles(&mut bus, &tab), before_tiles);

    let p3 = split(&mut bus, &p1, "below");
    let before_ids = pane_ids(&mut bus);
    let before_tiles = tiles(&mut bus, &tab);
    assert_eq!(
        error_of(
            &mut bus,
            "pane.split",
            json!({"pane": p1, "direction": "below"})
        ),
        "Rejected"
    );
    assert_eq!(pane_ids(&mut bus), before_ids);
    assert_eq!(tiles(&mut bus, &tab), before_tiles);
    assert_eq!(
        tiles(&mut bus, &tab),
        json!({"dir":"right","groups":[[p1, p3],[p2]]})
    );

    let p4 = split(&mut bus, &p2, "below");
    let full_ids = pane_ids(&mut bus);
    let full_tiles = tiles(&mut bus, &tab);
    assert_eq!(
        full_tiles,
        json!({"dir":"right","groups":[[p1, p3],[p2, p4]]})
    );
    for pane in [&p1, &p2, &p3, &p4] {
        for direction in ["right", "below"] {
            assert_eq!(
                error_of(
                    &mut bus,
                    "pane.split",
                    json!({"pane": pane, "direction": direction})
                ),
                "Rejected",
                "{pane} {direction}"
            );
            assert_eq!(pane_ids(&mut bus), full_ids);
            assert_eq!(tiles(&mut bus, &tab), full_tiles);
        }
    }

    assert_eq!(
        error_of(
            &mut bus,
            "pane.split",
            json!({"pane": p1, "direction": "up"})
        ),
        "Rejected"
    );
    assert_eq!(pane_ids(&mut bus), full_ids);
    assert_eq!(
        error_of(
            &mut bus,
            "pane.split",
            json!({"pane": "p-missing", "direction": "right"})
        ),
        "UnknownPane"
    );
    assert_eq!(pane_ids(&mut bus), full_ids);
}

#[test]
fn close_closes_up_the_group() {
    let mut bus = Bus::open();
    let p1 = bus.primary().to_string();
    let tab = tab_of(&mut bus, &p1);
    let p2 = split(&mut bus, &p1, "right");
    let p3 = split(&mut bus, &p1, "below");
    let p4 = split(&mut bus, &p2, "below");
    assert_eq!(
        tiles(&mut bus, &tab),
        json!({"dir":"right","groups":[[p1, p3],[p2, p4]]})
    );

    result(&mut bus, "pane.close", json!({"pane": p3}));
    assert_eq!(groups_of(&tiles(&mut bus, &tab)), json!([[p1], [p2, p4]]));

    result(&mut bus, "pane.close", json!({"pane": p1}));
    assert_eq!(
        tiles(&mut bus, &tab),
        json!({"dir":"below","groups":[[p2],[p4]]})
    );

    result(&mut bus, "pane.close", json!({"pane": p4}));
    assert_eq!(groups_of(&tiles(&mut bus, &tab)), json!([[p2]]));
}

#[test]
fn create_fills_the_first_free_tile() {
    let mut bus = Bus::open();
    let p1 = bus.primary().to_string();
    let tab = tab_of(&mut bus, &p1);

    let p2 = result(&mut bus, "pane.create", json!({}))["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        tiles(&mut bus, &tab),
        json!({"dir":"right","groups":[[p1],[p2]]})
    );

    let p3 = result(&mut bus, "pane.create", json!({}))["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(groups_of(&tiles(&mut bus, &tab)), json!([[p1, p3], [p2]]));

    let p4 = result(&mut bus, "pane.create", json!({}))["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        groups_of(&tiles(&mut bus, &tab)),
        json!([[p1, p3], [p2, p4]])
    );

    let p5 = result(&mut bus, "pane.create", json!({}))["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(pane_ids(&mut bus).contains(&p5), "fifth pane stays listed");
    let tiled = tiles(&mut bus, &tab);
    let flat: Vec<&str> = tiled["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|group| group.as_array().into_iter().flatten())
        .filter_map(|id| id.as_str())
        .collect();
    assert!(!flat.contains(&p5.as_str()), "{tiled}");
    assert_eq!(flat.len(), 4, "{tiled}");

    let other = result(&mut bus, "tab.create", json!({}))["id"]
        .as_str()
        .unwrap()
        .to_string();
    // `pane.create` always lands on the first tab, so fill `other` by moving extras.
    result(&mut bus, "pane.move", json!({"pane": p5, "tab": other}));
    assert_eq!(
        tiles(&mut bus, &other),
        json!({"dir":"right","groups":[[p5]]})
    );
    for _ in 0..3 {
        let extra = result(&mut bus, "pane.create", json!({}))["id"]
            .as_str()
            .unwrap()
            .to_string();
        result(&mut bus, "pane.move", json!({"pane": extra, "tab": other}));
    }
    let dest_full = tiles(&mut bus, &other);
    let dest_count: usize = dest_full["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|group| group.as_array().map(|g| g.len()).unwrap_or(0))
        .sum();
    assert_eq!(dest_count, 4, "{dest_full}");

    result(&mut bus, "pane.move", json!({"pane": p4, "tab": other}));
    assert!(
        pane_ids(&mut bus).contains(&p4),
        "moved pane stays in the destination tab"
    );
    let dest = tiles(&mut bus, &other);
    let dest_flat: Vec<&str> = dest["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|group| group.as_array().into_iter().flatten())
        .filter_map(|id| id.as_str())
        .collect();
    assert!(
        !dest_flat.contains(&p4.as_str()),
        "full tab leaves the moved pane untiled: {dest}"
    );
    assert_eq!(groups_of(&tiles(&mut bus, &tab)), json!([[p1, p3], [p2]]));
}

#[test]
fn old_layout_without_tiles_still_loads() {
    let dir = scratch("old-layout");
    let path = dir.join("layout.json");
    let layout = Layout::open("zsh", "/tmp/t.sock", None, true);
    let pane = layout.pane().to_string();
    let mut value: Value = serde_json::from_str(&layout.to_json()).unwrap();
    if let Some(tabs) = value["tabs"].as_array_mut() {
        for tab in tabs {
            tab.as_object_mut().map(|tab| tab.remove("tiles"));
        }
    }
    fs::write(&path, value.to_string()).unwrap();
    let loaded = Layout::load(&path).unwrap();
    assert_eq!(loaded.pane(), pane);
    let saved: Value = serde_json::from_str(&loaded.to_json()).unwrap();
    assert!(
        saved["tabs"][0].get("tiles").is_some(),
        "loaded tree writes tiles: {saved}"
    );
}

#[test]
fn shell_exit_closes_up_the_tiles() {
    let dir = scratch("exit");
    let state = dir.join("state");
    let socket = dir.join("control");
    let socket = socket.to_str().unwrap();
    let shell = PathBuf::from("/bin/bash");
    let mut server = serve(&shell, &state, socket);
    let _keep = Reap(server.id());
    wait_until(|| Path::new(socket).exists(), "socket");
    wait_until(
        || rpc(socket, "view.frame", "{}").contains("\"status\":\"edit"),
        "prompt",
    );
    let p1 = rpc_result(socket, "pane.list", json!({}))[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let tab = rpc_result(socket, "pane.list", json!({}))[0]["tab"]
        .as_str()
        .unwrap()
        .to_string();
    let split = rpc_result(
        socket,
        "pane.split",
        json!({"pane": p1, "direction": "right"}),
    );
    let p2 = split["id"].as_str().unwrap().to_string();
    wait_until(
        || {
            rpc_result(socket, "pane.list", json!({}))
                .as_array()
                .is_some_and(|panes| panes.iter().any(|pane| pane["id"] == p2))
        },
        "split pane",
    );
    wait_until(
        || !rpc_result(socket, "block.run", json!({"pane": p2, "command": "exit"})).is_null(),
        "exit p2",
    );
    wait_until(
        || {
            let listed = rpc_result(socket, "pane.list", json!({}));
            listed.as_array().is_some_and(|panes| {
                panes.iter().all(|pane| pane["id"] != p2)
                    && panes
                        .iter()
                        .find(|pane| pane["tab"] == tab)
                        .is_some_and(|pane| pane["tiles"]["groups"] == json!([[p1]]))
            })
        },
        "tiles close up after exit",
    );
    let _ = Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .status();
    let _ = server.wait();
}

#[test]
fn tiles_survive_a_restart() {
    let dir = scratch("restart");
    let state = dir.join("state");
    let socket = dir.join("control");
    let socket_s = socket.to_str().unwrap().to_string();
    let shell = script(
        &dir.join("shell.sh"),
        "#!/bin/sh\ntrap 'exit' HUP\nprintf '\\033]133;A\\007\\033]133;B\\007'\nsleep 60\n",
    );
    let start = || {
        let server = serve(&shell, &state, &socket_s);
        wait_until(|| socket.exists(), "socket");
        wait_until(
            || rpc(&socket_s, "view.frame", "{}").contains("\"status\":\"edit"),
            "prompt",
        );
        server
    };
    let mut server = start();
    let keep = Reap(server.id());
    let p1 = rpc_result(&socket_s, "pane.list", json!({}))[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let tab = rpc_result(&socket_s, "pane.list", json!({}))[0]["tab"]
        .as_str()
        .unwrap()
        .to_string();
    let p2 = rpc_result(
        &socket_s,
        "pane.split",
        json!({"pane": p1, "direction": "right"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let p3 = rpc_result(
        &socket_s,
        "pane.split",
        json!({"pane": p1, "direction": "below"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let before = rpc_tiles(&socket_s, &tab);
    assert_eq!(before, json!({"dir":"right","groups":[[p1, p3],[p2]]}));

    let _ = Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .status();
    wait_until(|| server.try_wait().unwrap().is_some(), "server exit");
    drop(keep);

    let mut server = start();
    let keep = Reap(server.id());
    wait_until(|| rpc_tiles(&socket_s, &tab) == before, "tiles restored");
    assert_eq!(rpc_tiles(&socket_s, &tab), before);

    let _ = Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .status();
    wait_until(|| server.try_wait().unwrap().is_some(), "second exit");
    drop(keep);

    break_shell(&state.join("layout.json"), &p3);

    let mut server = start();
    let _keep = Reap(server.id());
    wait_until(
        || {
            let listed = rpc_result(&socket_s, "pane.list", json!({}));
            listed.as_array().is_some_and(|panes| {
                panes
                    .iter()
                    .any(|pane| pane["id"] == p3 && pane["aborted"].as_bool() == Some(true))
            })
        },
        "failed spawn aborted",
    );
    let after = rpc_tiles(&socket_s, &tab);
    let flat: Vec<String> = after["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|group| group.as_array().into_iter().flatten())
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect();
    assert!(!flat.contains(&p3), "failed pane leaves tiles: {after}");
    assert!(flat.contains(&p1) && flat.contains(&p2), "{after}");

    let _ = Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .status();
    let _ = server.wait();
}

#[test]
fn split_with_ssh_tiles_the_remote_pane() {
    let mut bus = Bus::open();
    let p1 = bus.primary().to_string();
    let tab = tab_of(&mut bus, &p1);
    let split = result(
        &mut bus,
        "pane.split",
        json!({"pane": p1, "direction": "right", "ssh": ["me@box"]}),
    );
    let p2 = split["id"].as_str().unwrap().to_string();
    assert_eq!(
        tiles(&mut bus, &tab),
        json!({"dir":"right","groups":[[p1],[p2]]})
    );
    assert_eq!(bus.record(&p2).unwrap().ssh, Some(vec!["me@box".into()]));

    let dir = scratch("ssh-layout");
    let path = dir.join("layout.json");
    let mut layout = Layout::open("zsh", "/tmp/t.sock", None, true);
    let pane = layout.pane().to_string();
    let child = layout.split(&pane, "right").unwrap();
    layout.set_ssh(&child, vec!["me@box".into()]);
    layout.save(&path).unwrap();
    let saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let child_saved = saved["panes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == child)
        .unwrap();
    assert_eq!(child_saved["ssh"], json!(["me@box"]));
    assert_eq!(
        saved["tabs"][0]["tiles"],
        json!({"dir":"right","groups":[[pane],[child]]})
    );
    let loaded = Layout::load(&path).unwrap();
    assert_eq!(
        loaded.record(&child).unwrap().ssh,
        Some(vec!["me@box".into()])
    );
}

fn rpc_result(socket: &str, method: &str, params: Value) -> Value {
    let reply = rpc(socket, method, &params.to_string());
    serde_json::from_str::<Value>(&reply).unwrap_or_else(|_| panic!("{reply}"))["result"].clone()
}

fn rpc_tiles(socket: &str, tab: &str) -> Value {
    rpc_result(socket, "pane.list", json!({}))
        .as_array()
        .into_iter()
        .flatten()
        .find(|pane| pane["tab"].as_str() == Some(tab))
        .map(|pane| pane["tiles"].clone())
        .unwrap_or(Value::Null)
}

fn break_shell(path: &Path, pane: &str) {
    let text = fs::read_to_string(path).expect("layout");
    let mut value: Value = serde_json::from_str(&text).expect("layout json");
    let panes = value["panes"].as_array_mut().expect("panes");
    let item = panes
        .iter_mut()
        .find(|item| item["id"].as_str() == Some(pane))
        .expect("pane");
    item["shell"] = Value::String("/no/such/ptyra-m42-shell".to_string());
    fs::write(path, value.to_string()).expect("rewrite layout");
}

fn serve(shell: &PathBuf, state: &PathBuf, socket: &str) -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("SHELL", shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_STATE", state)
        .env("PTYRA_GRID_DIR", temp::dir())
        .env("PTYRA_SOCKET", socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("serve")
}

fn script(path: &PathBuf, text: &str) -> PathBuf {
    fs::write(path, text).expect("script");
    let mut perms = fs::metadata(path).expect("meta").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).expect("chmod");
    path.clone()
}

fn rpc(socket: &str, method: &str, params: &str) -> String {
    let mut stream = UnixStream::connect(socket).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    writeln!(
        stream,
        r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{params}}}"#
    )
    .expect("write");
    stream.flush().expect("flush");
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if stream.read_exact(&mut byte).is_err() {
            break;
        }
        if byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
    }
    String::from_utf8_lossy(&line).into_owned()
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(30));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m42-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

struct Reap(u32);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-TERM", &self.0.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        thread::sleep(Duration::from_millis(50));
        let _ = Command::new("kill")
            .args(["-KILL", &self.0.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[path = "support/temp.rs"]
mod temp;

/// Zooming the zoomed pane again unzooms its tab, and the layout names an ssh pane's
/// destination.
#[test]
fn zoom_again_unzooms_and_layout_names_the_ssh_destination() {
    let mut bus = Bus::open();
    let p1 = bus.primary().to_string();
    let p2 = result(
        &mut bus,
        "pane.split",
        json!({"pane": p1, "direction": "right", "ssh": ["-p", "2222", "box.tail"]}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let zoomed = |layout: &Value, id: &str| {
        layout["panes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pane| pane["id"] == id)
            .unwrap()
            .clone()
    };
    let layout = result(&mut bus, "pane.zoom", json!({"pane": p1}))["layout"].clone();
    assert_eq!(zoomed(&layout, &p1)["zoomed"], true, "{layout}");
    assert_eq!(zoomed(&layout, &p2)["zoomed"], false, "{layout}");
    assert_eq!(zoomed(&layout, &p2)["ssh"], "box.tail", "{layout}");
    assert_eq!(zoomed(&layout, &p1)["ssh"], Value::Null, "{layout}");
    let layout = result(&mut bus, "pane.zoom", json!({"pane": p1}))["layout"].clone();
    assert_eq!(zoomed(&layout, &p1)["zoomed"], false, "{layout}");
}

/// The layout names the host from the pane's last OSC 7, and keeps its saved cwd.
#[test]
fn layout_names_the_host_the_shell_reports() {
    let mut bus = Bus::open();
    let p1 = bus.primary().to_string();
    let host = |bus: &mut Bus| {
        let layout = result(bus, "pane.zoom", json!({"pane": p1.clone()}))["layout"].clone();
        result(bus, "pane.zoom", json!({"pane": p1.clone()}));
        layout["panes"][0]["host"].clone()
    };
    assert_eq!(host(&mut bus), Value::Null);
    bus.feed(&p1, b"\x1b]7;file://box.tail/home/me\x07");
    assert_eq!(host(&mut bus), "box.tail");
    bus.feed(&p1, b"\x1b]7;file:///tmp\x07");
    assert_eq!(host(&mut bus), Value::Null);
}
