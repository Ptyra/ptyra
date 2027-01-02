#[path = "../../test-support/ext.rs"]
mod ext;
#[path = "../../../crates/ptyra/tests/support/temp.rs"]
mod temp;
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

struct Server(std::process::Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn wait(mut check: impl FnMut() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn hot_install_labels_then_clears_after_layout_change() {
    let dir = temp::dir();
    for args in [
        vec!["init", "-q", "-b", "fix-auth"],
        vec!["remote", "add", "origin", "git@github.com:Team/App.git"],
    ] {
        assert!(Command::new("git")
            .current_dir(&dir)
            .args(args)
            .status()
            .unwrap()
            .success());
    }
    for (name, path) in [("git", "/usr/bin/git"), ("cat", "/bin/cat")] {
        std::os::unix::fs::symlink(path, dir.join(name)).unwrap();
    }
    let gh = dir.join("gh");
    fs::write(
        &gh,
        r#"#!/bin/sh
set -eu
test "$*" = "api graphql --hostname github.com --input -"
cat >> "$FIXTURE/queries"
cat "$FIXTURE/response"
"#,
    )
    .unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    for tool in ["open", "xdg-open", "explorer.exe"] {
        let path = dir.join(tool);
        fs::write(
            &path,
            r#"#!/bin/sh
echo "$1" >> "$FIXTURE/opened"
"#,
        )
        .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let response = dir.join("response");
    let update = |sha: &str, state: &str, review: &str| {
        let pr = json!({"number":128,"headRefOid":sha,"commits":{"nodes":[{"commit":{"oid":sha,"statusCheckRollup":{"state":state}}}]},
            "reviewDecision":if review.is_empty(){"APPROVED"}else{"CHANGES_REQUESTED"},
            "latestOpinionatedReviews":{"nodes":[{"id":review,"state":"CHANGES_REQUESTED"}]}});
        fs::write(
            &response,
            json!({"data":{"repository":{"p0":{"nodes":[pr]}}}}).to_string(),
        )
        .unwrap();
    };
    update("a", "FAILURE", "r1");
    let socket = format!("{}/test.sock", dir.display());
    let _server = Server(
        Command::new(ext::ptyra_bin())
            .arg("serve")
            .current_dir(&dir)
            .env("PATH", &dir)
            .env("FIXTURE", &dir)
            .env("SHELL", "/bin/sh")
            .env("PTYRA_SKIP_USER_RC", "1")
            .env("PTYRA_GRID_DIR", &dir)
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", dir.join("state"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait(|| std::path::Path::new(&socket).exists());
    ext::install(&socket, "github", env!("CARGO_BIN_EXE_github"));
    let frame = || ext::rpc_account(&socket, "view.frame", "{}", None);
    wait(|| frame().contains("#128 open · checks failing"));
    assert!(frame().contains("https://github.com/team/app/pull/128"));
    let queries = || fs::read_to_string(dir.join("queries")).unwrap();
    assert!(queries().contains("fix-auth"));
    let call = |method: &str, params: Value| {
        let reply: Value = serde_json::from_str(&ext::rpc_account(
            &socket,
            method,
            &params.to_string(),
            None,
        ))
        .unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    };
    let asks = || {
        call("view.frame", json!({}))["asks"]
            .as_array()
            .unwrap()
            .clone()
    };
    let secret = fs::read_to_string(dir.join("state/view.secret")).unwrap();
    let view = call("view.attach", json!({"secret":secret}));
    let answer = |id: &Value, choice: &str| {
        call(
            "view.answer",
            json!({"client":view["id"],"token":view["token"],"id":id,"choice":choice}),
        )
    };
    let input = || {
        if !dir.join("state/pty_in").exists() {
            return 0;
        }
        fs::read_dir(dir.join("state/pty_in"))
            .unwrap()
            .map(|entry| entry.unwrap().metadata().unwrap().len())
            .sum::<u64>()
    };
    let before = input();
    let rows = asks();
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row["choices"], json!(["Open", "Dismiss"]));
        let reply = ext::rpc_account(
            &socket,
            "extension.cancel",
            &json!({"id":row["id"],"pane":row["pane"]}).to_string(),
            None,
        );
        assert!(reply.contains("Rejected"));
        answer(
            &row["id"],
            if row["prompt"].as_str().unwrap().starts_with("Checks failed") {
                "Open"
            } else {
                "Dismiss"
            },
        );
    }
    let opened = dir.join("opened");
    wait(|| opened.exists());
    assert_eq!(input(), before);
    let refresh = || {
        call("pane.create", json!({}));
    };
    refresh();
    wait(|| queries().lines().count() == 2);
    assert!(asks().is_empty());
    call(
        "extension.reload",
        json!({"name":"github","client":view["id"],"token":view["token"]}),
    );
    wait(|| queries().lines().count() == 3 && frame().contains("#128 open"));
    assert!(asks().is_empty());
    update("b", "FAILURE", "r2");
    refresh();
    wait(|| asks().len() == 2);
    update("c", "SUCCESS", "");
    refresh();
    wait(|| frame().contains("checks passing") && asks().is_empty());
    assert_eq!(
        call("ask.list", json!({}))
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["state"] == "cancelled")
            .count(),
        2
    );
    assert_eq!(
        fs::read_to_string(opened).unwrap(),
        "https://github.com/team/app/pull/128\n"
    );
    fs::write(&response, r#"{"data":{"repository":{"p0":{"nodes":[]}}}}"#).unwrap();
    refresh();
    wait(|| !frame().contains("#128 open"));
    assert_eq!(queries().lines().count(), 6);
    update("d", "FAILURE", "");
    refresh();
    wait(|| asks().len() == 1);
    // A network failure is not news about the pull request.
    let working = fs::read_to_string(&gh).unwrap();
    let asked = asks();
    fs::write(&gh, "#!/bin/sh\necho x >> \"$FIXTURE/failed\"\nexit 1\n").unwrap();
    refresh();
    wait(|| dir.join("failed").exists());
    std::thread::sleep(Duration::from_millis(1500));
    assert!(frame().contains("#128 open"));
    assert_eq!(asks(), asked);
    // Someone's fork can have a branch with this name.
    fs::write(&gh, working).unwrap();
    let mut fork: Value = serde_json::from_str(&fs::read_to_string(&response).unwrap()).unwrap();
    fork["data"]["repository"]["p0"]["nodes"][0]["isCrossRepository"] = json!(true);
    fs::write(&response, fork.to_string()).unwrap();
    refresh();
    wait(|| !frame().contains("#128 open") && asks().is_empty());
    update("e", "FAILURE", "");
    refresh();
    wait(|| asks().len() == 1);
    fs::write(&gh, "#!/bin/sh\nexit 4\n").unwrap();
    refresh();
    wait(|| !frame().contains("#128 open") && asks().is_empty());
    assert!(call("extension.list", json!({}))
        .to_string()
        .contains("gh auth login"));
    fs::remove_file(&gh).unwrap();

    refresh();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!frame().contains("#128 open") && asks().is_empty());
}
