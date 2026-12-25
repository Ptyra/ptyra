#[path = "support/views.rs"]
mod views;

use serde_json::{json, Value};
use std::io::Write;
use std::os::unix::net::UnixStream;
use views::{setup, until};

type Rpc<'a> = dyn Fn(&str, Value) -> Value + 'a;

fn cursor_of(rpc: &Rpc) -> u64 {
    rpc("events.subscribe", json!({"filter":"notifications"}))["cursor"]
        .as_u64()
        .unwrap()
}

fn assert_notifications(rpc: &Rpc, since: u64, expected: Value) {
    let tail = rpc(
        "events.subscribe",
        json!({"filter":"notifications","since":since}),
    );
    let bodies: Vec<_> = tail["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| &event["body"])
        .collect();
    assert_eq!(json!(bodies), expected);
    assert_eq!(
        rpc("events.subscribe", json!({"filter":"notifications"}))["snapshot"],
        expected
    );
}

fn wait_prompt(rpc: &Rpc, pane: &Value) {
    let wait = rpc(
        "pane.wait_for",
        json!({"pane":pane,"until":"prompt","timeout":4000}),
    );
    assert_eq!(wait["ready"], true, "{wait}");
}

fn run_on_pane(rpc: &Rpc, pane: &Value, command: &str) -> Value {
    wait_prompt(rpc, pane);
    let ran = rpc(
        "block.run",
        json!({"pane":pane,"command":command,"wait":true,"timeout":4000}),
    );
    assert_eq!(ran["block"]["state"], "finished", "{ran}");
    rpc("input.release", json!({"pane":pane}));
    ran["block"].clone()
}

#[test]
fn notifications_name_their_pane() {
    let (server, rpc, p1, p2, [mut view, _]) = setup();
    assert_ne!(p1, p2);
    let since = cursor_of(&rpc);
    let ask = rpc("ask.open", json!({"pane":p2,"prompt":"Ship it?"}));
    assert_eq!(ask["state"], "open", "{ask}");
    // An open ask freezes submits on its pane.
    view["id"] = ask["id"].clone();
    view["choice"] = json!("yes");
    assert_eq!(rpc("view.answer", view)["state"], "answered");

    let block = run_on_pane(&rpc, &p2, "false");
    assert_eq!(block["exit_code"], 1);
    wait_prompt(&rpc, &p2);
    // Start the occupant without waiting for the report we send next.
    let mut occupant = UnixStream::connect(server.1.join("control")).unwrap();
    let params = json!({"pane":p2,"name":"codex","command":"exec sleep 5"});
    writeln!(
        occupant,
        "{}",
        json!({"jsonrpc":"2.0","id":1,"method":"occupant.start","params":params})
    )
    .unwrap();
    until(4, || rpc("occupant.list", json!({}))[0]["name"] == "codex");
    let reported = rpc(
        "occupant.report_state",
        json!({"name":"codex","state":"done"}),
    );
    assert_eq!(reported["state"], "done", "{reported}");

    assert_notifications(
        &rpc,
        since,
        json!([
            {"kind":"ask","pane":p2,"ask":ask["id"],"prompt":"Ship it?"},
            {"kind":"failed","pane":p2,"block":block["id"],"command":"false","exit":1},
            {"kind":"done","pane":p2,"name":"codex"}
        ]),
    );
}

#[test]
fn reported_agent_notifies_on_blocked_and_each_new_reply() {
    let (_server, rpc, p1, _, _) = setup();
    let since = cursor_of(&rpc);
    // Keep all reports in one command so a new prompt cannot clear the state.
    let command = format!(
        "for state in working blocked blocked working background background done clear idle; do '{}' report claude \"$state\" || exit 1; done",
        env!("CARGO_BIN_EXE_ptyra")
    );
    assert_eq!(run_on_pane(&rpc, &p1, &command)["exit_code"], 0);
    assert_notifications(
        &rpc,
        since,
        json!([
            {"kind":"agent","pane":p1,"name":"claude","state":"blocked"},
            {"kind":"agent","pane":p1,"name":"claude","state":"background"},
            {"kind":"agent","pane":p1,"name":"claude","state":"done"}
        ]),
    );
}

#[test]
fn notifications_never_carry_pane_output() {
    let (_server, rpc, p1, _, _) = setup();
    let since = cursor_of(&rpc);
    let block = run_on_pane(&rpc, &p1, r"printf 'noise\n\a\033]0;title\a'");
    assert_eq!(block["exit_code"], 0);
    assert_notifications(&rpc, since, json!([]));
}
