#[path = "support/views.rs"]
mod views;
use serde_json::{json, Value};
use views::{setup, until};
#[test]
fn views_show_different_panes() {
    let (_server, call, first, second, [mut a, b]) = setup();
    let before = call("view.frame", b.clone());
    a["pane"] = second.clone();
    assert_eq!(call("view.show", a.clone()), json!({"pane":second}));
    a.as_object_mut().unwrap().remove("pane");
    a["keys"] = json!("echo two\r");
    assert!(call("view.input", a.clone())["wrote"].as_u64().unwrap() > 0);
    let read = |pane: &Value| call("pane.read", json!({"target":"live","pane":pane})).to_string();
    until(5, || read(&second).contains("two"));
    assert!(!read(&first).contains("two"));
    let frame = call("view.frame", a.clone());
    assert_eq!(frame["text_pane"], second);
    assert!(frame["text"].as_str().unwrap().contains("two"));
    let search = |view: &Value| {
        call(
            "view.search",
            json!({"client":view["client"],"query":"two"}),
        )["hits"]
            .as_array()
            .unwrap()
            .len()
    };
    assert!(search(&a) > 0);
    assert_eq!(search(&b), 0);
    let other = call("view.frame", b);
    assert_eq!(other["text_pane"], first);
    assert_eq!(other["layout"]["keyboard"], first);
    assert_eq!(before["layout"]["keyboard"], other["layout"]["keyboard"]);
}

#[test]
fn view_show_rejects_bad_token_and_unknown_pane() {
    let (_server, call, first, second, [mut a, _]) = setup();
    a["pane"] = second.clone();
    let mut bad = a.clone();
    bad["token"] = json!("bad");
    assert_eq!(call("view.show", bad.clone()), "Rejected");
    bad.as_object_mut().unwrap().remove("token");
    assert_eq!(call("view.show", bad), "Rejected");
    assert_eq!(call("view.frame", a.clone())["shown"], first);
    call("pane.close", json!({"pane":second}));
    assert_eq!(call("view.show", a.clone()), "UnknownPane");
    assert_eq!(call("view.frame", a)["shown"], first);
}

#[test]
fn shown_pane_closing_falls_back() {
    let (_server, call, first, second, [mut a, _]) = setup();
    a["pane"] = second.clone();
    assert_eq!(call("view.show", a.clone()), json!({"pane":second}));
    call("pane.close", json!({"pane":second}));
    let frame = call("view.frame", a.clone());
    assert_eq!(frame["shown"], first);
    assert!(frame["notices"]
        .as_array()
        .unwrap()
        .contains(&json!({"kind":"pane_gone","pane":second})));
    a.as_object_mut().unwrap().remove("pane");
    a["keys"] = json!("echo fallback\r");
    call("view.input", a);
    until(5, || {
        call("pane.read", json!({"target":"live","pane":first}))
            .to_string()
            .contains("fallback")
    });
}

#[test]
fn focus_follows_active_view() {
    let (server, call, _, _, [a, mut b]) = setup();
    assert_eq!(call("view.focus", b.clone()), json!({"focused":true}));
    b["keys"] = json!("printf '\\033]52;c;aGk=\\a'\r");
    call("view.input", b.clone());
    until(5, || call("view.frame", b.clone())["clipboard"] == "hi");
    assert!(call("view.frame", a)["clipboard"].is_null());

    let dsr = r#"stty raw -echo; printf '\033[?996n'; r=$(dd bs=1 count=9 2>/dev/null); stty sane; [ "$r" = "$(printf '\033[?997;2n')" ] && echo is'light'"#;
    b["keys"] = json!(format!("{dsr}\r"));
    call("view.input", b.clone());
    until(5, || {
        call("view.frame", b.clone())["text"]
            .as_str()
            .unwrap()
            .contains("islight")
    });
    let records = std::fs::read_to_string(server.1.join("records.jsonl")).unwrap();
    assert!(records.contains(r#""t":"terminal""#), "{records}");
}

#[test]
fn view_focus_rejects_bad_token() {
    let (_server, call, _, _, [mut a, b]) = setup();
    let mut bad = b.clone();
    bad["token"] = json!("bad");
    assert_eq!(call("view.focus", bad.clone()), "Rejected");
    bad.as_object_mut().unwrap().remove("token");
    assert_eq!(call("view.focus", bad.clone()), "Rejected");
    a["keys"] = json!("printf '\\033]52;c;aGk=\\a'\r");
    call("view.input", a.clone());
    until(5, || call("view.frame", a.clone())["clipboard"] == "hi");
    assert!(call("view.frame", b.clone())["clipboard"].is_null());
    assert_eq!(call("view.focus", b), json!({"focused":true}));
}
