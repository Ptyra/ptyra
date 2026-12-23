use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn repository(url: &str) -> Option<String> {
    let path = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, repo) = path.split_once('/')?;
    [owner, repo]
        .iter()
        .all(|part| {
            !matches!(*part, "" | "." | "..")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
        .then(|| path.to_ascii_lowercase())
}

/// The GitHub repository, branch, and commit checked out at `cwd`.
fn checkout(cwd: &str) -> Option<(String, String, String)> {
    if !std::path::Path::new(cwd).is_absolute() {
        return None;
    }
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(cwd)
            .env("LC_ALL", "C")
            .args(args)
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8(output.stdout).ok())?
    };
    let branch = git(&["symbolic-ref", "--quiet", "--short", "HEAD"])?;
    let remotes = git(&["remote", "-v"])?;
    let repo = remotes
        .lines()
        .filter(|line| line.ends_with("(fetch)"))
        .filter_map(|line| {
            let (name, url) = line.split_once('\t')?;
            Some((
                name != "origin",
                repository(url.split_whitespace().next()?)?,
            ))
        })
        .min()?
        .1;
    let head = git(&["rev-parse", "HEAD"]).unwrap_or_default();
    Some((repo, branch.trim().into(), head.trim().into()))
}

enum Fetched {
    Data(Value),
    /// `gh` is missing or signed out.
    NoAccess,
    /// The network or GitHub failed. What is known still stands.
    Failed,
}

// One query per repository, even for different branches in sibling worktrees.
fn fetch(repo: &str, branches: &[&str]) -> Fetched {
    let (owner, name) = repo.split_once('/').unwrap_or_default();
    let mut vars = json!({"owner":owner,"name":name});
    let mut args = String::from("$owner:String!,$name:String!");
    let mut fields = String::new();
    for (i, branch) in branches.iter().enumerate() {
        args.push_str(&format!(",$b{i}:String!"));
        vars[format!("b{i}")] = json!(branch);
        fields.push_str(&format!("p{i}:pullRequests(first:20,states:[OPEN],headRefName:$b{i},orderBy:{{field:UPDATED_AT,direction:DESC}})"));
        fields.push_str(
            " { nodes { number headRefOid isCrossRepository reviewDecision
            latestOpinionatedReviews(last:100) { nodes { id state } }
            commits(last:1) { nodes { commit { oid statusCheckRollup { state } } } }
        } } ",
        );
    }
    let query = format!("query({args}){{repository(owner:$owner,name:$name){{{fields}}}}}");
    let Ok(mut child) = Command::new("gh")
        .args(["api", "graphql", "--hostname", "github.com", "--input", "-"])
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
    else {
        return Fetched::NoAccess;
    };
    let _ = writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({"query":query,"variables":vars})
    );
    let Ok(output) = child.wait_with_output() else {
        return Fetched::Failed;
    };
    // gh exits 4 when it needs a sign-in.
    if output.status.code() == Some(4) {
        return Fetched::NoAccess;
    }
    match serde_json::from_slice::<Value>(&output.stdout) {
        Ok(mut response) if output.status.success() => {
            Fetched::Data(response["data"]["repository"].take())
        }
        _ => Fetched::Failed,
    }
}

/// A fork's branch can share this one's name. Its pull request counts only when it is
/// what is checked out here, as after `gh pr checkout`.
fn matching<'a>(prs: &'a Value, head: &str) -> Option<&'a Value> {
    prs["nodes"]
        .as_array()?
        .iter()
        .find(|pr| pr["isCrossRepository"] != true || pr["headRefOid"] == head)
}

#[derive(Default)]
struct Status {
    labels: BTreeMap<String, Value>,
    alerts: BTreeMap<(String, String, String), String>,
    /// Panes whose state could not be read this time.
    unknown: BTreeSet<String>,
}

fn record(status: &mut Status, pane: &str, repo: &str, branch: &str, pr: &Value) -> Option<()> {
    let number = pr["number"].as_u64()?;
    let checks = match pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"].as_str() {
        Some("FAILURE" | "ERROR") => "checks failing",
        Some("SUCCESS") => "checks passing",
        Some(_) => "checks pending",
        None => "no checks",
    };
    let review = match pr["reviewDecision"].as_str() {
        Some("CHANGES_REQUESTED") => " · changes requested",
        Some("APPROVED") => " · approved",
        _ => "",
    };
    let url = format!("https://github.com/{repo}/pull/{number}");
    status.labels.insert(
        pane.into(),
        json!({"text":format!("#{number} open · {checks}{review}"),"url":url}),
    );
    let mut alert = |key: String, reason: &str| {
        status.alerts.insert(
            (pane.into(), url.clone(), key),
            format!("{reason} on #{number} ({branch}). Open the pull request?"),
        );
    };
    if checks == "checks failing" {
        if let Some(sha) = pr["headRefOid"].as_str() {
            if pr["commits"]["nodes"][0]["commit"]["oid"] == sha {
                alert(format!("commit:{sha}"), "Checks failed");
            }
        }
    }
    if pr["reviewDecision"] == "CHANGES_REQUESTED" {
        for review in pr["latestOpinionatedReviews"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if review["state"] == "CHANGES_REQUESTED" {
                if let Some(id) = review["id"].as_str() {
                    alert(format!("review:{id}"), "Changes requested");
                }
            }
        }
    }
    Some(())
}

fn labels(panes: &[(String, String, String)]) -> Status {
    let mut repos = BTreeMap::<_, BTreeMap<_, Vec<_>>>::new();
    for (id, cwd, _) in panes {
        if let Some((repo, branch, head)) = checkout(cwd) {
            repos
                .entry(repo)
                .or_default()
                .entry(branch)
                .or_default()
                .push((id, head));
        }
    }
    let mut result = Status::default();
    for (repo, branches) in repos {
        let data = match fetch(
            &repo,
            &branches.keys().map(String::as_str).collect::<Vec<_>>(),
        ) {
            Fetched::Data(data) => data,
            Fetched::NoAccess => continue,
            Fetched::Failed => {
                let ids = branches.values().flatten();
                result.unknown.extend(ids.map(|(id, _)| id.to_string()));
                continue;
            }
        };
        for (i, (branch, ids)) in branches.iter().enumerate() {
            for (id, head) in ids {
                if let Some(pr) = matching(&data[format!("p{i}")], head) {
                    record(&mut result, id, &repo, branch, pr);
                }
            }
        }
    }
    result
}

fn open_browser(url: &str) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if std::env::var_os("WSL_DISTRO_NAME").is_some() {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    match Command::new(program).arg(url).status() {
        Ok(status) if status.success() => (),
        _ => eprintln!("Could not open {url} with {program}"),
    }
}

/// In the state directory, because an update replaces this extension's own.
const ANSWERED: &str = "../../github-answered.json";

fn main() -> io::Result<()> {
    // Clone with close-on-exec so git and gh never inherit the bus.
    let mut stream = unsafe { UnixStream::from_raw_fd(3) }.try_clone()?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut rpc = |method: &str, params: Value| -> io::Result<Value> {
        writeln!(
            stream,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
        )?;
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut reply: Value = serde_json::from_str(&line)?;
        if reply.get("error").is_some()
            && !matches!(
                method,
                "extension.label" | "extension.ask" | "extension.cancel"
            )
        {
            return Err(io::Error::other(line));
        }
        Ok(reply["result"].take())
    };
    // Registering reports this extension as running, so the cursor comes first.
    let mut cursor = rpc("events.subscribe", json!({"filter":"asks"}))?["cursor"].clone();
    rpc("extension.register", json!({"name":"github","methods":[]}))?;
    let mut pending = BTreeMap::<String, (String, String, String)>::new();
    // Only acknowledged alerts survive reload. An unanswered ask must be restored.
    let mut answered: BTreeSet<(String, String, String)> = match fs::read(ANSWERED) {
        Ok(data) => serde_json::from_slice(&data)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => BTreeSet::new(),
        Err(e) => return Err(e),
    };
    let mut seen = answered.clone();
    let mut previous = Vec::new();
    let mut shown = BTreeMap::new();
    let mut due = Instant::now();
    loop {
        let updates = rpc("events.subscribe", json!({"filter":"asks","since":cursor}))?;
        cursor = updates["cursor"].clone();
        for event in updates["events"].as_array().into_iter().flatten() {
            let row = &event["body"];
            if row["state"] == "answered" || row["state"] == "cancelled" {
                if let Some(key) = pending.remove(row["id"].as_str().unwrap_or_default()) {
                    if row["state"] == "answered" {
                        if row["choice"] == "Open" {
                            open_browser(&key.1);
                        }
                        answered.insert(key);
                        fs::write("answered.tmp", serde_json::to_vec(&answered)?)?;
                        fs::rename("answered.tmp", ANSWERED)?;
                    }
                }
            }
        }
        let rows = rpc("pane.list", json!({}))?;
        let mut panes: Vec<(String, String, String)> = rows
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| {
                Some((
                    p["id"].as_str()?.into(),
                    p["cwd"].as_str().unwrap_or_default().into(),
                    p["tab"].as_str()?.into(),
                ))
            })
            .collect();
        panes.sort();
        if previous != panes || Instant::now() >= due {
            let Status {
                labels: mut next,
                alerts,
                unknown,
            } = labels(&panes);
            // A pane that moved is not the one its label was read for.
            let stayed = |id: &String| {
                panes
                    .iter()
                    .any(|pane| pane.0 == *id && previous.contains(pane))
            };
            for (id, label) in &shown {
                if unknown.contains(id) && stayed(id) {
                    next.insert(id.clone(), Value::clone(label));
                }
            }
            for (id, key) in &pending {
                if !alerts.contains_key(key) && !(unknown.contains(&key.0) && stayed(&key.0)) {
                    rpc("extension.cancel", json!({"pane":key.0,"id":id}))?;
                }
            }
            pending.retain(|_, key| panes.iter().any(|p| p.0 == key.0));
            seen.retain(|key: &(String, String, String)| panes.iter().any(|p| p.0 == key.0));
            answered.retain(|key| seen.contains(key));
            for (key, prompt) in alerts {
                if !seen.contains(&key) {
                    let row = rpc(
                        "extension.ask",
                        json!({"pane":key.0,"prompt":prompt,"choices":["Open","Dismiss"]}),
                    )?;
                    if let Some(id) = row["id"].as_str() {
                        pending.insert(id.into(), key.clone());
                        seen.insert(key);
                    }
                }
            }
            for (id, _, _) in &panes {
                if shown.get(id) != next.get(id) {
                    let mut params = next.get(id).cloned().unwrap_or(json!({"text":""}));
                    params["pane"] = json!(id);
                    rpc("extension.label", params)?;
                }
            }
            shown = next;
            previous = panes;
            due = Instant::now() + Duration::from_secs(60);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[test]
fn remote_hosts_are_exact() {
    for url in [
        "git@github.com:Team/App.git",
        "https://github.com/team/app",
        "ssh://git@github.com/team/app.git",
    ] {
        assert_eq!(repository(url).as_deref(), Some("team/app"));
    }
    for url in [
        "https://github.com.evil/team/app",
        "git@github.com:../app",
        "https://github.com/team/app/x",
    ] {
        assert!(repository(url).is_none());
    }
}
