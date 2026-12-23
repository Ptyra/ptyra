#[path = "support/views.rs"]
mod views;
use ptyra::frame::{decode_all, ServerFrame};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};
use views::{setup, until};

fn hello(server: &views::Server, view: &Value) -> (BufReader<UnixStream>, Value) {
    let mut s =
        UnixStream::connect(server.1.join(format!("ptyra-{}.grid.sock", server.0.id()))).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    writeln!(
        s,
        "{}",
        json!({"proto":1,"caps":[],"view":view["client"],"view_token":view["token"]})
    )
    .unwrap();
    let mut reader = BufReader::new(s);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    (reader, serde_json::from_str(&line).unwrap())
}
fn run(call: &impl Fn(&str, Value) -> Value, pane: &Value, command: &str) {
    until(5, || {
        let r = call(
            "block.run",
            json!({"pane":pane,"command":command,"wait":true}),
        );
        if r == "Busy" {
            return false;
        }
        assert!(r.is_object(), "{r}");
        true
    });
}
fn read_frame(s: &mut BufReader<UnixStream>) -> Vec<u8> {
    let mut len = [0; 4];
    s.read_exact(&mut len).unwrap();
    let mut bytes = len.to_vec();
    bytes.resize(4 + u32::from_le_bytes(len) as usize, 0);
    s.read_exact(&mut bytes[4..]).unwrap();
    bytes
}

#[test]
fn grid_follows_shown_pane() {
    let (server, call, first, second, [mut a, _]) = setup();
    a["pane"] = second.clone();
    call("view.show", a.clone());
    let (mut s, w) = hello(&server, &a);
    assert_eq!(w["proto"], 1);
    run(&call, &second, "echo grid-two");
    let mut rows = Vec::new();
    let mut last = None;
    loop {
        let bytes = read_frame(&mut s);
        let frame = decode_all(&bytes).unwrap().pop().unwrap();
        let (pane, seq) = match frame {
            ServerFrame::Snapshot(f) => {
                rows = f.rows;
                (f.pane, f.seq)
            }
            ServerFrame::GridDiff(f) => {
                assert_eq!(last, Some(f.base_seq));
                for row in f.rows {
                    rows[usize::from(row.y)] = row.cells;
                }
                (f.pane, f.seq)
            }
            _ => panic!(),
        };
        last = Some(seq);
        assert_ne!(pane, first);
        assert_eq!(pane, second);
        if rows
            .iter()
            .flatten()
            .map(|c| c.text.as_str())
            .collect::<String>()
            .contains("grid-two")
        {
            break;
        }
        writeln!(s.get_mut(), "{}", json!({"ack":seq})).unwrap();
    }
    writeln!(s.get_mut(), "{}", json!({"raw_off":0,"max_bytes":4096})).unwrap();
    let raw = read_frame(&mut s);
    assert_eq!(&raw[4..6], &ptyra::frame::SCROLLBACK.to_le_bytes());
    assert!(String::from_utf8_lossy(&raw[14..]).contains("grid-two"));
    for pane in [&first, &second] {
        a["pane"] = pane.clone();
        assert_eq!(call("view.show", a.clone())["pane"], *pane);
        assert_snapshot(&mut s, pane);
    }
    call("pane.close", json!({"pane":second}));
    assert_snapshot(&mut s, &first);
}

fn assert_snapshot(s: &mut BufReader<UnixStream>, pane: &Value) {
    let frame = decode_all(&read_frame(s)).unwrap().pop().unwrap();
    let ServerFrame::Snapshot(snapshot) = frame else {
        panic!("expected snapshot")
    };
    assert_eq!(snapshot.pane, *pane);
}

#[test]
fn second_view_on_a_pane_does_not_resize() {
    let (server, call, _, second, views) = setup();
    let [mut a, mut b] = views.map(|mut v| {
        v["pane"] = second.clone();
        call("view.show", v.clone());
        let (s, w) = hello(&server, &v);
        assert_eq!(w["proto"], 1);
        s
    });
    for (s, rows, cols) in [(&mut b, 20, 70), (&mut a, 30, 100)] {
        writeln!(
            s.get_mut(),
            "{}",
            json!({"resize":{"rows":rows,"cols":cols}})
        )
        .unwrap();
        // The resize and the command use different sockets, so either can land first.
        until(5, || {
            run(&call, &second, "stty size");
            call("input.release", json!({"pane":second}));
            call("pane.read", json!({"target":"live","pane":second}))
                .to_string()
                .contains(if cols == 70 { "20 80" } else { "30 100" })
        });
    }
}
#[test]
fn grid_hello_with_bad_view_token_is_rejected() {
    let (server, call, _, second, [mut a, _]) = setup();
    a["token"] = json!("bad");
    let (mut s, w) = hello(&server, &a);
    assert_eq!(w, json!({"error":"Rejected"}));
    assert_eq!(s.read(&mut [0]).unwrap(), 0);
    run(&call, &second, "echo alive");
}
