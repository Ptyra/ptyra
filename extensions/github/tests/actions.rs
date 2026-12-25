//! The actions a person takes from a pane (M56), against a real server and real Git with a
//! local stand-in for GitHub.
#[path = "../../test-support/ext.rs"]
mod ext;
#[path = "../../../crates/ptyra/tests/support/temp.rs"]
mod temp;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::{fs::PermissionsExt, net::UnixStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};

struct Server(std::process::Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=T", "-c", "user.email=t@example.org"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn script(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

const GH: &str = r#"#!/bin/sh
case "$1 $2" in
"api graphql")
  input=$(cat)
  case "$input" in
  *mergeStateStatus*) cat "$FIXTURE/pull.json" ;;
  *"issues(first"*) echo '{"data":{"repository":{"issues":{"nodes":[{"number":7,"title":"Fix the login page"}]}}}}' ;;
  *"issue(number"*) echo '{"data":{"repository":{"defaultBranchRef":{"name":"main"},"issue":{"title":"Fix the login page","body":"It is\u001b[201~ broken"}}}}' ;;
  *) echo '{"data":{"repository":{}}}' ;;
  esac ;;
"pr create") for a in "$@"; do echo "$a"; done > "$FIXTURE/created"; cat >> "$FIXTURE/created"
  echo "https://github.com/Team/App/pull/12" ;;
"pr merge") echo "$*" >> "$FIXTURE/merged" ;;
"run view") sleep 6; printf 'test\tUnit\t2026-12-24T10:00:00.1Z \033[31mlogin failed\033[0m\n' ;;
*) exit 1 ;;
esac
"#;

#[test]
fn a_person_creates_merges_reads_failures_and_starts_issues() {
    let dir = temp::dir();
    let bare = dir.join("bare.git");
    let repo = dir.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&dir, &["init", "-q", "--bare", bare.to_str().unwrap()]);
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&repo, &["push", "-q", bare.to_str().unwrap(), "main"]);
    git(
        &repo,
        &["remote", "add", "origin", "git@github.com:Team/App.git"],
    );
    let ssh = dir.join("fake-ssh");
    script(
        &ssh,
        "#!/bin/sh\nfor last; do :; done\ncase \"$last\" in\n*receive-pack*) exec /usr/bin/git receive-pack \"$FIXTURE/bare.git\" ;;\n*) exec /usr/bin/git upload-pack \"$FIXTURE/bare.git\" ;;\nesac\n",
    );
    git(&repo, &["config", "core.sshCommand", ssh.to_str().unwrap()]);
    git(&repo, &["config", "ssh.variant", "simple"]);
    git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    script(&dir.join("gh"), GH);
    for (name, path) in [
        ("git", "/usr/bin/git"),
        ("cat", "/bin/cat"),
        ("sleep", "/bin/sleep"),
    ] {
        std::os::unix::fs::symlink(path, dir.join(name)).unwrap();
    }
    let pull = |nodes: Value| {
        let mut data = json!({"isFork":false,"defaultBranchRef":{"name":"main"},"squashMergeAllowed":true,
            "mergeCommitAllowed":false,"rebaseMergeAllowed":false});
        data["pullRequests"] = json!({"nodes": nodes});
        fs::write(
            dir.join("pull.json"),
            json!({"data":{"repository":data}}).to_string(),
        )
        .unwrap();
    };
    pull(json!([]));
    let socket = format!("{}/test.sock", dir.display());
    let _server = Server(
        Command::new(ext::ptyra_bin())
            .arg("serve")
            .current_dir(&repo)
            .env("PATH", &dir)
            .env("FIXTURE", &dir)
            .env("SHELL", "/bin/bash")
            .env("PTYRA_SKIP_USER_RC", "1")
            .env("PTYRA_GRID_DIR", &dir)
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", dir.join("state"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    while !Path::new(&socket).exists() {
        assert!(start.elapsed() < Duration::from_secs(20));
        thread::sleep(Duration::from_millis(50));
    }
    ext::install(&socket, "github", env!("CARGO_BIN_EXE_github"));
    let rpc = |method: &str, params: Value| -> Result<Value, String> {
        let mut stream = UnixStream::connect(&socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        writeln!(
            stream,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        let mut reply: Value = serde_json::from_str(&line).unwrap();
        match reply["error"]["message"].as_str() {
            Some(error) => Err(error.to_owned()),
            None => Ok(reply["result"].take()),
        }
    };
    let secret = fs::read_to_string(dir.join("state/view.secret")).unwrap();
    let view = rpc("view.attach", json!({"secret":secret})).unwrap();
    let panes = rpc("pane.list", json!({})).unwrap();
    let pane = panes[0]["id"].clone();
    let act = |method: &str, mut params: Value| {
        params["pane"] = pane.clone();
        params["client"] = view["id"].clone();
        params["token"] = view["token"].clone();
        rpc(method, params)
    };
    // The extension learns of a new pane within a second.
    let start = Instant::now();
    while act("github.status", json!({})).is_err_and(|e| e.contains("not on this computer")) {
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(100));
    }

    // Without a view's token nothing is forwarded.
    for method in ["github.status", "github.create", "github.merge"] {
        let bare = rpc(method, json!({"pane":pane}));
        assert_eq!(bare.unwrap_err(), "Rejected");
        let forged = rpc(
            method,
            json!({"pane":pane,"client":view["id"],"token":"no"}),
        );
        assert_eq!(forged.unwrap_err(), "Rejected");
    }

    // Create: the default branch and a branch without commits are refused.
    let head = || git(&repo, &["rev-parse", "HEAD"]);
    let new = |branch: &str| json!({"branch":branch,"head":head(),"title":"--draft fix","body":"Because","base":"main","draft":false});
    let status = act("github.status", json!({})).unwrap();
    assert!(status["refused"]
        .as_str()
        .unwrap()
        .contains("default branch"));
    assert!(act("github.create", new("main"))
        .unwrap_err()
        .contains("another branch"));
    git(&repo, &["checkout", "-q", "-b", "fix"]);
    assert!(act("github.create", new("fix"))
        .unwrap_err()
        .contains("no commits"));
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "Fix it"]);
    fs::write(repo.join("left"), "x").unwrap();
    let status = act("github.status", json!({})).unwrap();
    assert_eq!(status["commits"], json!(["Fix it"]));
    assert_eq!(status["changed"], 1);
    assert!(status["refused"].is_null() && status["pr"].is_null());
    // What the person saw must still be there.
    let mut old = new("fix");
    old["head"] = json!("0000");
    assert!(act("github.create", old).unwrap_err().contains("moved"));
    let pushed = || {
        Command::new("git")
            .current_dir(&bare)
            .args(["rev-parse", "--verify", "-q", "refs/heads/fix"])
            .output()
            .unwrap()
            .stdout
    };
    // Opening the dialog runs no filter of the repository's own.
    let ran = dir.join("ran");
    let filter = format!("/usr/bin/touch {}; cat", ran.display());
    git(&repo, &["config", "filter.x.clean", &filter]);
    fs::write(repo.join(".git/info/attributes"), "* filter=x\n").unwrap();
    let status = act("github.status", json!({})).unwrap();
    assert!(status["changed"].is_null() && !ran.exists(), "{status}");
    git(&repo, &["config", "--unset", "filter.x.clean"]);
    // Nor its `ssh` command, which a partial clone would use to read a missing commit.
    let marked = format!("/usr/bin/touch {}; false", ran.display());
    git(&repo, &["config", "core.sshCommand", &marked]);
    git(&repo, &["config", "remote.origin.promisor", "true"]);
    git(&repo, &["config", "extensions.partialClone", "origin"]);
    let start = git(&repo, &["rev-parse", "main"]);
    let object = repo
        .join(".git/objects")
        .join(&start[..2])
        .join(&start[2..]);
    let aside = dir.join("aside");
    fs::rename(&object, &aside).unwrap();
    let _ = act("github.status", json!({}));
    assert!(!ran.exists());
    fs::rename(&aside, &object).unwrap();
    git(&repo, &["config", "core.sshCommand", ssh.to_str().unwrap()]);
    for key in ["remote.origin.promisor", "extensions.partialClone"] {
        git(&repo, &["config", "--unset", key]);
    }
    // A remote can push somewhere other than the repository shown.
    let elsewhere = "git@github.com:Other/App.git";
    git(&repo, &["config", "remote.origin.pushurl", elsewhere]);
    let refused = act("github.create", new("fix")).unwrap_err();
    assert!(refused.contains("somewhere other"), "{refused}");
    git(&repo, &["config", "--unset", "remote.origin.pushurl"]);
    assert!(pushed().is_empty() && !dir.join("created").exists());
    let made = act("github.create", new("fix")).unwrap();
    assert_eq!(made["url"], "https://github.com/Team/App/pull/12");
    assert_eq!(String::from_utf8(pushed()).unwrap().trim(), head());
    let created = fs::read_to_string(dir.join("created")).unwrap();
    assert!(created.contains("--title=--draft fix\n--body-file=-\nBecause"));
    assert!(!created.contains("\n--draft\n"), "{created}");
    assert_eq!(
        git(&repo, &["rev-parse", "--abbrev-ref", "fix@{u}"]),
        "origin/fix"
    );

    // Merge: only when ready, and only the commit that was shown.
    let sha = head();
    let pr = |state: &str, merge: &str| {
        json!([{"number":12,"title":"Fix","isDraft":false,"headRefOid":sha,"baseRefName":"main",
            "isCrossRepository":false,"reviewDecision":null,"mergeStateStatus":merge,
            "commits":{"nodes":[{"commit":{"oid":sha,"statusCheckRollup":{"state":state,"contexts":{"nodes":[
                {"__typename":"CheckRun","name":"test","conclusion":state,"databaseId":99,
                 "detailsUrl":"https://github.com/Team/App/actions/runs/1/job/99"}]}}}}]}}])
    };
    let merge = |method: &str, seen: &str| json!({"branch":"fix","head":head(),"number":12,"pr_head":seen,"pr_base":"main","method":method});
    pull(pr("FAILURE", "BLOCKED"));
    assert!(act("github.merge", merge("squash", &sha))
        .unwrap_err()
        .contains("failing"));

    // A log that takes longer than an ordinary call still arrives, as plain text.
    let failed = act(
        "github.failures",
        json!({"number":12,"pr_head":sha,"pr_base":"main"}),
    )
    .unwrap();
    let text = failed["text"].as_str().unwrap();
    assert!(text.ends_with("\nlogin failed"), "{text:?}");
    assert!(text.contains("pull request #12 (fix)") && !text.contains('\u{1b}'));

    pull(pr("PENDING", "CLEAN"));
    assert!(act("github.merge", merge("squash", &sha))
        .unwrap_err()
        .contains("not finished"));
    pull(pr("SUCCESS", "BLOCKED"));
    assert!(act("github.merge", merge("squash", &sha))
        .unwrap_err()
        .contains("branch rule"));
    pull(pr("SUCCESS", "CLEAN"));
    assert!(act("github.status", json!({})).unwrap()["pr"]["blocked"].is_null());
    assert!(act("github.merge", merge("squash", "old"))
        .unwrap_err()
        .contains("changed"));
    let mut moved = merge("squash", &sha);
    moved["pr_base"] = json!("release");
    assert!(act("github.merge", moved).unwrap_err().contains("changed"));
    assert!(act("github.merge", merge("merge", &sha))
        .unwrap_err()
        .contains("does not allow"));
    assert!(!dir.join("merged").exists());
    act("github.merge", merge("squash", &sha)).unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("merged")).unwrap(),
        format!("pr merge 12 --repo=github.com/team/app --squash --match-head-commit={sha}\n")
    );
    // A squash leaves the branch's own commit out of the base, so it is not offered again.
    pull(json!([]));
    let file = dir.join("pull.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    data["data"]["repository"]["merged"] = json!({"nodes":[{"number":12,"headRefOid":sha}]});
    fs::write(&file, data.to_string()).unwrap();
    assert!(act("github.create", new("fix"))
        .unwrap_err()
        .contains("#12 already merged"));

    // An issue starts from the default branch as GitHub has it, not from this pane's commit.
    let other = dir.join("other");
    git(
        &dir,
        &["clone", "-q", "-b", "main", bare.to_str().unwrap(), "other"],
    );
    git(&other, &["commit", "-q", "--allow-empty", "-m", "newer"]);
    git(&other, &["push", "-q", "origin", "main"]);
    assert_eq!(
        act("github.issues", json!({})).unwrap(),
        json!([{"number":7,"title":"Fix the login page"}])
    );
    // The fetch updates a reference, but the repository's hook for that stays off.
    let hook = repo.join(".git/hooks/reference-transaction");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let touch = format!("#!/bin/sh\n/usr/bin/touch {}\n", ran.display());
    script(&hook, &touch);
    let issue = act("github.issue", json!({"number":7})).unwrap();
    assert!(!ran.exists());
    fs::remove_file(hook).unwrap();
    assert_eq!(issue["branch"], "issue-7-fix-the-login-page");
    assert!(issue["text"].as_str().unwrap().ends_with("It is broken"));
    let split = rpc(
        "pane.split",
        json!({"pane":pane,"direction":"right","worktree":{"branch":issue["branch"],"base":issue["base"]}}),
    )
    .unwrap();
    assert!(split["id"].is_string());
    let tree = dir.join("repo.worktrees/issue-7-fix-the-login-page");
    assert_eq!(git(&tree, &["log", "-1", "--format=%s"]), "newer");
}
