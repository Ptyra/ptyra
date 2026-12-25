mod actions;

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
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

/// What is checked out in a pane's directory.
struct Checkout {
    repo: String,
    remote: String,
    branch: String,
    head: String,
}

fn checkout(cwd: &str) -> Option<Checkout> {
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
    let (_, repo, remote) = remotes
        .lines()
        .filter_map(|line| {
            let (name, url) = line.split_once('\t')?;
            // A partial clone adds its filter after "(fetch)".
            let mut words = url.split_whitespace();
            let repo = repository(words.next()?)?;
            (words.next()? == "(fetch)").then(|| (name != "origin", repo, name.to_owned()))
        })
        .min()?;
    let head = git(&["rev-parse", "HEAD"]).unwrap_or_default();
    Some(Checkout {
        repo,
        remote,
        branch: branch.trim().into(),
        head: head.trim().into(),
    })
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
    graphql(&query, vars)
}

/// Runs one query on a repository and returns that repository.
fn graphql(query: &str, vars: Value) -> Fetched {
    let mut gh = Command::new("gh");
    gh.args(["api", "graphql", "--hostname", "github.com", "--input", "-"]);
    let input = json!({"query":query,"variables":vars}).to_string() + "\n";
    let output = match actions::run(gh, &input) {
        Ok(output) => output,
        Err(e) if e.kind() == io::ErrorKind::TimedOut => return Fetched::Failed,
        Err(_) => return Fetched::NoAccess,
    };
    // gh exits 4 when it needs a sign-in.
    if output.status.code() == Some(4) {
        return Fetched::NoAccess;
    }
    match serde_json::from_slice::<Value>(&output.stdout) {
        Ok(mut response) if output.status.success() => {
            Fetched::Data(response["data"]["repository"].take())
        }
        _ => {
            eprint!("{}", String::from_utf8_lossy(&output.stderr));
            Fetched::Failed
        }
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
        if let Some(Checkout {
            repo, branch, head, ..
        }) = checkout(cwd)
        {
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
    let stream = unsafe { UnixStream::from_raw_fd(3) }.try_clone()?;
    let reader = BufReader::new(stream.try_clone()?);
    let stream = Arc::new(Mutex::new(stream));
    let local = Arc::new(Mutex::new(BTreeMap::<String, String>::new()));
    let refresh = Arc::new(AtomicBool::new(false));
    let (replies, answers) = mpsc::channel();
    {
        let (stream, local, refresh) = (stream.clone(), local.clone(), refresh.clone());
        // A person's call arrives between replies and can take a while, so each has a thread.
        std::thread::spawn(move || {
            for line in reader.lines().map_while(Result::ok) {
                let call = match serde_json::from_str::<Value>(&line) {
                    Ok(mut value) if !value["extension_call"].is_null() => {
                        value["extension_call"].take()
                    }
                    _ if replies.send(line).is_ok() => continue,
                    _ => return,
                };
                let (stream, refresh) = (stream.clone(), refresh.clone());
                let pane = call["params"]["pane"].as_str().unwrap_or_default();
                let cwd = local.lock().unwrap().get(pane).cloned();
                std::thread::spawn(move || {
                    let method = call["method"].as_str().unwrap_or_default();
                    let done = cwd
                        .ok_or_else(|| "This pane is not on this computer.".to_string())
                        .and_then(|cwd| actions::call(method, &call["params"], &cwd));
                    if matches!(method, "github.create" | "github.merge") {
                        refresh.store(true, Ordering::Relaxed);
                    }
                    let reply = match done {
                        Ok(result) => json!({"id":call["id"],"result":result}),
                        Err(error) => json!({"id":call["id"],"error":error}),
                    };
                    let _ = writeln!(
                        stream.lock().unwrap(),
                        "{}",
                        json!({"extension_reply":reply})
                    );
                });
            }
        });
    }
    let rpc = |method: &str, params: Value| -> io::Result<Value> {
        writeln!(
            stream.lock().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
        )?;
        let line: String = answers
            .recv()
            .map_err(|_| io::Error::from(io::ErrorKind::UnexpectedEof))?;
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
    rpc(
        "extension.register",
        json!({"name":"github","methods":actions::METHODS}),
    )?;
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
            .filter(|p| p["ssh"].is_null())
            .filter_map(|p| {
                Some((
                    p["id"].as_str()?.into(),
                    p["cwd"].as_str().unwrap_or_default().into(),
                    p["tab"].as_str()?.into(),
                ))
            })
            .collect();
        panes.sort();
        *local.lock().unwrap() = panes
            .iter()
            .map(|(id, cwd, _)| (id.clone(), cwd.clone()))
            .collect();
        if previous != panes || refresh.swap(false, Ordering::Relaxed) || Instant::now() >= due {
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
