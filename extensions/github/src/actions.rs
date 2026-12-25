//! What a person can do from a pane (M56). The server forwards these calls only with a
//! view's token, so an agent in a pane cannot make them.

use super::{checkout, graphql, matching, repository, Checkout, Fetched};
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

pub const METHODS: [&str; 6] = [
    "github.status",
    "github.create",
    "github.merge",
    "github.failures",
    "github.issues",
    "github.issue",
];

/// For one command outside a call, such as the label poll.
const LIMIT: Duration = Duration::from_secs(25);
/// The server stops waiting for a call after 60 s, so its commands share a little less.
const CALL_LIMIT: Duration = Duration::from_secs(55);
thread_local! {
    static DEADLINE: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}
const LOG_CHARS: usize = 8_000;

type Reply = Result<Value, String>;

pub fn call(method: &str, params: &Value, cwd: &str) -> Reply {
    DEADLINE.set(Some(Instant::now() + CALL_LIMIT));
    let here = checkout(cwd).ok_or("This pane is not on a branch of a GitHub repository.")?;
    match method {
        "github.status" => status(&here, cwd),
        "github.create" => create(&here, cwd, params),
        "github.merge" => merge(&here, cwd, params),
        "github.failures" => failures(&here, cwd, params),
        "github.issues" => issues(&here),
        "github.issue" => issue(&here, cwd, params),
        _ => Err("Rejected".into()),
    }
}

/// Runs a command to its end, or stops it at the limit.
pub fn run(mut command: Command, input: &str) -> io::Result<Output> {
    let mut child = command
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_owned();
    std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    fn drain(mut pipe: impl Read + Send + 'static) -> std::sync::mpsc::Receiver<Vec<u8>> {
        let (done, output) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            let _ = done.send(bytes);
        });
        output
    }
    let stdout = drain(child.stdout.take().unwrap());
    let stderr = drain(child.stderr.take().unwrap());
    let deadline = DEADLINE.get().unwrap_or_else(|| Instant::now() + LIMIT);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // A helper left running by git or gh can hold the pipes open.
    let rest = Duration::from_secs(2);
    Ok(Output {
        status,
        stdout: stdout.recv_timeout(rest).unwrap_or_default(),
        stderr: stderr.recv_timeout(rest).unwrap_or_default(),
    })
}

/// The command's output, or the end of what it said went wrong.
fn output(command: Command, input: &str) -> Result<String, String> {
    let name = command.get_program().to_string_lossy().into_owned();
    match run(command, input) {
        Ok(out) if out.status.success() => Ok(clean(&String::from_utf8_lossy(&out.stdout))),
        Ok(out) => {
            let said = clean(&String::from_utf8_lossy(&out.stderr));
            let said = tail(said.trim(), 600);
            Err(if said.is_empty() {
                format!("{name} failed.")
            } else {
                said
            })
        }
        Err(e) if e.kind() == io::ErrorKind::TimedOut => Err(format!(
            "{name} took too long and was stopped. Check GitHub before trying again."
        )),
        Err(_) => Err(format!("{name} is not installed.")),
    }
}

fn git(cwd: &str, args: &[&str]) -> Result<String, String> {
    let mut git = Command::new("git");
    git.current_dir(cwd).args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "log.showSignature=false",
    ]);
    // Only a push runs the repository's hooks, because the person asked for that push.
    if args[0] != "push" {
        git.args(["-c", "core.hooksPath=/dev/null"]);
    }
    // In a partial clone, even reading can fetch, through the repository's own `ssh` command.
    if !matches!(args[0], "push" | "fetch") {
        git.env("GIT_ALLOW_PROTOCOL", "");
    }
    git.args(args);
    output(git, "")
}

fn gh(args: &[String], input: &str) -> Result<String, String> {
    let mut gh = Command::new("gh");
    gh.args(args);
    output(gh, input)
}

fn query(repo: &str, args: &str, fields: &str, mut vars: Value) -> Reply {
    let (owner, name) = repo.split_once('/').unwrap_or_default();
    vars["owner"] = json!(owner);
    vars["name"] = json!(name);
    let query = format!(
        "query($owner:String!,$name:String!{args}){{repository(owner:$owner,name:$name){{{fields}}}}}"
    );
    match graphql(&query, vars) {
        Fetched::Data(data) if !data.is_null() => Ok(data),
        Fetched::NoAccess => {
            Err("Install gh on this computer and sign in with: gh auth login".into())
        }
        _ => Err(format!("GitHub did not answer for {repo}. Try again.")),
    }
}

/// Text from GitHub or a tool, without the control characters a terminal would obey or the
/// direction marks that make text read differently from what it is.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.next_if_eq(&'[').is_some() {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
        } else if matches!(c, '\n' | '\t')
            || !(c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        {
            out.push(c);
        }
    }
    out
}

fn tail(text: &str, chars: usize) -> String {
    let skip = text.chars().count().saturating_sub(chars);
    text.chars().skip(skip).collect()
}

fn text(value: &Value) -> String {
    clean(value.as_str().unwrap_or_default())
}

const PULL: &str = "isFork defaultBranchRef{name} mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed
    pullRequests(first:20,states:[OPEN],headRefName:$branch,orderBy:{field:UPDATED_AT,direction:DESC}) { nodes {
        number title isDraft headRefOid baseRefName isCrossRepository reviewDecision mergeStateStatus
        commits(last:1) { nodes { commit { oid statusCheckRollup { state contexts(first:100) { nodes {
            __typename
            ... on CheckRun { name conclusion detailsUrl databaseId }
            ... on StatusContext { context state targetUrl }
        } } } } } }
    } }
    merged: pullRequests(last:20,states:[MERGED],headRefName:$branch) { nodes { number headRefOid } }";

/// The repository and this branch's open pull request.
fn pull(here: &Checkout) -> Result<(Value, Option<Value>), String> {
    let data = query(
        &here.repo,
        ",$branch:String!",
        PULL,
        json!({"branch":here.branch}),
    )?;
    let pr = matching(&data["pullRequests"], &here.head).cloned();
    Ok((data, pr))
}

fn rollup(pr: &Value) -> &Value {
    &pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]
}

fn checks(pr: &Value) -> &'static str {
    if pr["commits"]["nodes"][0]["commit"]["oid"] != pr["headRefOid"] {
        return "pending";
    }
    match rollup(pr)["state"].as_str() {
        Some("FAILURE" | "ERROR") => "failing",
        Some("SUCCESS") => "passing",
        Some(_) => "pending",
        None => "none",
    }
}

/// Why this pull request cannot be merged now.
fn blocked(pr: &Value) -> Option<String> {
    let base = text(&pr["baseRefName"]);
    let why = match (checks(pr), pr["mergeStateStatus"].as_str()) {
        _ if pr["isDraft"] == true => "It is a draft.".into(),
        ("failing", _) => "Its checks are failing.".into(),
        ("pending", _) => "Its checks have not finished.".into(),
        _ if pr["reviewDecision"] == "CHANGES_REQUESTED" => "A reviewer asked for changes.".into(),
        (_, Some("CLEAN" | "HAS_HOOKS")) => return None,
        (_, Some("DIRTY")) => format!("It conflicts with {base}."),
        (_, Some("BEHIND")) => format!("It is behind {base}."),
        (_, Some("BLOCKED")) => "A branch rule blocks it, such as a review it still needs.".into(),
        _ => "GitHub has not worked out whether it can merge. Refresh in a moment.".into(),
    };
    Some(why)
}

fn methods(data: &Value) -> Vec<&'static str> {
    [
        ("squashMergeAllowed", "squash"),
        ("mergeCommitAllowed", "merge"),
        ("rebaseMergeAllowed", "rebase"),
    ]
    .into_iter()
    .filter(|(allowed, _)| data[allowed] == true)
    .map(|(_, method)| method)
    .collect()
}

/// The branch's own commit subjects, newest first. `None` when the base was never fetched.
fn commits(here: &Checkout, cwd: &str, base: &str) -> Option<Vec<String>> {
    let range = format!("refs/remotes/{}/{base}..{}", here.remote, here.head);
    let log = git(cwd, &["log", "--format=%s", "--max-count=50", &range, "--"]).ok()?;
    Some(log.lines().map(str::to_owned).collect())
}

/// A squash or rebase merge leaves the branch's own commits out of the base, so only
/// GitHub knows that this one is in.
fn merged<'a>(here: &Checkout, data: &'a Value) -> Option<&'a Value> {
    let nodes = data["merged"]["nodes"].as_array()?;
    nodes.iter().find(|pr| pr["headRefOid"] == here.head)
}

fn refusal(here: &Checkout, data: &Value, commits: &Option<Vec<String>>) -> Option<String> {
    let base = text(&data["defaultBranchRef"]["name"]);
    if data["isFork"] == true {
        Some("This is a fork. Open its pull request on github.com.".into())
    } else if base.is_empty() || base == here.branch {
        Some(format!(
            "{} is the default branch. Switch to a branch of its own first.",
            here.branch
        ))
    } else if let Some(pr) = merged(here, data) {
        Some(format!("#{} already merged this commit.", pr["number"]))
    } else if commits.as_ref().is_some_and(Vec::is_empty) {
        Some(format!("{} has no commits of its own yet.", here.branch))
    } else {
        None
    }
}

/// How many files are not committed. `None` when counting would run a filter program that
/// only this repository's own config names: opening the dialog must not run it.
fn changed(cwd: &str) -> Option<usize> {
    let mut config = Command::new("git");
    config.current_dir(cwd).args([
        "config",
        "--show-scope",
        "--name-only",
        "--get-regexp",
        // The user's own LFS filter would also run programs that these local `lfs` keys name.
        r"^(filter|lfs\.extension|lfs\.customtransfer)\.|^lfs\..*standalonetransferagent$",
    ]);
    let filters = run(config, "").ok()?;
    // The user's own filters (git lfs) are fine. Exit 1 means there are none.
    let own = String::from_utf8(filters.stdout)
        .ok()?
        .lines()
        .all(|line| line.starts_with("global\t") || line.starts_with("system\t"));
    if !own || !matches!(filters.status.code(), Some(0 | 1)) {
        return None;
    }
    // A submodule has a config of its own, so its files are not read.
    let status = git(cwd, &["status", "--porcelain", "--ignore-submodules=dirty"]);
    Some(status.ok()?.lines().count())
}

fn status(here: &Checkout, cwd: &str) -> Reply {
    let (data, pr) = pull(here)?;
    let base = text(&data["defaultBranchRef"]["name"]);
    let commits = commits(here, cwd, &base);
    let pr = pr.map(|pr| {
        let failed: Vec<String> = failed(&pr).into_iter().map(|check| check.name).collect();
        json!({
            "number": pr["number"],
            "title": text(&pr["title"]),
            "url": format!("https://github.com/{}/pull/{}", here.repo, pr["number"]),
            "head": pr["headRefOid"],
            "base": text(&pr["baseRefName"]),
            "draft": pr["isDraft"],
            "checks": checks(&pr),
            "failed": failed,
            "review": pr["reviewDecision"],
            "blocked": blocked(&pr),
            "methods": methods(&data),
        })
    });
    Ok(json!({
        "repo": here.repo,
        "branch": here.branch,
        "head": here.head,
        "base": base,
        "refused": refusal(here, &data, &commits),
        "commits": commits.unwrap_or_default(),
        "changed": changed(cwd),
        "pr": pr,
    }))
}

/// The dialog's branch and commit must still be what the pane has.
fn unmoved(here: &Checkout, params: &Value) -> Result<(), String> {
    if params["branch"] == here.branch && params["head"] == here.head {
        Ok(())
    } else {
        Err("The pane moved to another branch or commit. Refresh and check it again.".into())
    }
}

fn create(here: &Checkout, cwd: &str, params: &Value) -> Reply {
    unmoved(here, params)?;
    let field = |name: &str| params[name].as_str().unwrap_or_default().trim().to_owned();
    let (title, base) = (field("title"), field("base"));
    if title.is_empty() || base.is_empty() || base == here.branch {
        return Err("A pull request needs a title and another branch as its base.".into());
    }
    let (data, pr) = pull(here)?;
    if let Some(pr) = pr {
        return Err(format!(
            "#{} is already open for this branch.",
            pr["number"]
        ));
    }
    let default = text(&data["defaultBranchRef"]["name"]);
    if let Some(why) = refusal(here, &data, &commits(here, cwd, &default)) {
        return Err(why);
    }
    // Git can push somewhere other than it fetches from.
    let to = git(cwd, &["remote", "get-url", "--push", "--all", &here.remote])?;
    if repository(to.trim()).as_ref() != Some(&here.repo) {
        return Err(format!(
            "{} pushes somewhere other than {}. Push from the pane instead.",
            here.remote, here.repo
        ));
    }
    // The exact commit that was shown, and never by force.
    let refspec = format!("{}:refs/heads/{}", here.head, here.branch);
    git(cwd, &["push", &here.remote, &refspec]).map_err(|e| format!("The push failed. {e}"))?;
    let upstream = format!("--set-upstream-to={}/{}", here.remote, here.branch);
    let _ = git(cwd, &["branch", &upstream, &here.branch]);
    let mut args = vec![
        "pr".into(),
        "create".into(),
        format!("--repo=github.com/{}", here.repo),
        format!("--head={}", here.branch),
        format!("--base={base}"),
        format!("--title={title}"),
        "--body-file=-".into(),
    ];
    if params["draft"] == true {
        args.push("--draft".into());
    }
    let said = gh(&args, &field("body"))
        .map_err(|e| format!("The branch was pushed, but the pull request was not opened. {e}"))?;
    let prefix = format!("https://github.com/{}/pull/", here.repo);
    let url = said
        .split_whitespace()
        .rfind(|word| word.to_ascii_lowercase().starts_with(&prefix));
    Ok(json!({"url": url}))
}

/// The pull request the dialog showed, if it is still the same one.
fn shown(here: &Checkout, params: &Value) -> Result<(Value, Value), String> {
    let (data, pr) = pull(here)?;
    let pr = pr.filter(|pr| {
        pr["number"].is_u64()
            && pr["number"] == params["number"]
            && pr["headRefOid"] == params["pr_head"]
            && text(&pr["baseRefName"]) == params["pr_base"]
    });
    let pr = pr.ok_or("The pull request changed on GitHub. Refresh and check it again.")?;
    Ok((data, pr))
}

fn merge(here: &Checkout, _cwd: &str, params: &Value) -> Reply {
    unmoved(here, params)?;
    let (data, pr) = shown(here, params)?;
    if let Some(why) = blocked(&pr) {
        return Err(why);
    }
    let method = methods(&data)
        .into_iter()
        .find(|method| params["method"] == *method)
        .ok_or("This repository does not allow that way of merging.")?;
    gh(
        &[
            "pr".into(),
            "merge".into(),
            pr["number"].to_string(),
            format!("--repo=github.com/{}", here.repo),
            format!("--{method}"),
            format!("--match-head-commit={}", text(&pr["headRefOid"])),
        ],
        "",
    )?;
    Ok(json!({}))
}

struct Failed {
    name: String,
    url: String,
    /// The GitHub Actions job, whose log can be read.
    job: Option<u64>,
}

fn failed(pr: &Value) -> Vec<Failed> {
    rollup(pr)["contexts"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|check| {
            if check["__typename"] == "CheckRun" {
                matches!(
                    check["conclusion"].as_str()?,
                    "FAILURE" | "TIMED_OUT" | "STARTUP_FAILURE" | "ACTION_REQUIRED" | "CANCELLED"
                )
                .then(|| {
                    let url = text(&check["detailsUrl"]);
                    let actions =
                        url.starts_with("https://github.com/") && url.contains("/actions/");
                    Failed {
                        name: text(&check["name"]),
                        job: check["databaseId"].as_u64().filter(|_| actions),
                        url,
                    }
                })
            } else {
                matches!(check["state"].as_str()?, "FAILURE" | "ERROR").then(|| Failed {
                    name: text(&check["context"]),
                    url: text(&check["targetUrl"]),
                    job: None,
                })
            }
        })
        .collect()
}

/// `gh` writes a log's escapes as text, such as `^[[36;1m`.
fn uncolor(line: &str) -> String {
    let mut parts = line.split("^[[");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let rest = part.trim_start_matches(|c: char| c.is_ascii_digit() || c == ';');
        match rest.strip_prefix(|c: char| c.is_ascii_alphabetic()) {
            Some(rest) => out.push_str(rest),
            None => out.extend(["^[[", part]),
        }
    }
    out
}

/// `gh` puts the job, the step, and a timestamp before each line.
fn log_line(line: &str) -> &str {
    let line = line.splitn(3, '\t').nth(2).unwrap_or(line);
    let line = line.trim_start_matches('\u{feff}');
    match line.split_once(' ') {
        Some((stamp, rest)) if stamp.ends_with('Z') && stamp.contains('T') => rest,
        _ => line,
    }
}

fn failures(here: &Checkout, _cwd: &str, params: &Value) -> Reply {
    let (_, pr) = shown(here, params)?;
    let failed = failed(&pr);
    if failed.is_empty() {
        return Err("No check is failing now. Refresh to see the latest.".into());
    }
    let logs = failed.iter().filter(|check| check.job.is_some()).count();
    let share = LOG_CHARS / logs.clamp(1, 3);
    let mut out = format!(
        "These checks failed on pull request #{} ({}) at commit {:.7}.\n",
        pr["number"],
        here.branch,
        text(&pr["headRefOid"])
    );
    let mut read = 0;
    for check in failed {
        out.push_str(&format!("\n{}\n{}\n", check.name, check.url));
        let Some(job) = check.job.filter(|_| read < 3) else {
            continue;
        };
        read += 1;
        let log = gh(
            &[
                "run".into(),
                "view".into(),
                format!("--job={job}"),
                "--log-failed".into(),
                format!("--repo=github.com/{}", here.repo),
            ],
            "",
        );
        let log = match log {
            Ok(log) => log
                .lines()
                .map(|line| uncolor(log_line(line)))
                .collect::<Vec<_>>()
                .join("\n"),
            Err(_) => "(Its log could not be read.)".into(),
        };
        out.push_str(tail(log.trim(), share).trim());
        out.push('\n');
    }
    Ok(json!({"text": out.trim_end()}))
}

fn issues(here: &Checkout) -> Reply {
    let data = query(
        &here.repo,
        "",
        "issues(first:50,states:[OPEN],orderBy:{field:UPDATED_AT,direction:DESC}){nodes{number title}}",
        json!({}),
    )?;
    let rows: Vec<Value> = data["issues"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|issue| json!({"number": issue["number"], "title": text(&issue["title"])}))
        .collect();
    Ok(json!(rows))
}

fn branch_name(number: u64, title: &str) -> String {
    let mut name = format!("issue-{number}");
    let words = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty());
    for word in words {
        if name.len() + word.len() >= 48 {
            break;
        }
        name.push('-');
        name.push_str(&word.to_ascii_lowercase());
    }
    name
}

fn issue(here: &Checkout, cwd: &str, params: &Value) -> Reply {
    let number = params["number"].as_u64().ok_or("Rejected")?;
    let data = query(
        &here.repo,
        ",$number:Int!",
        "defaultBranchRef{name} issue(number:$number){title body}",
        json!({"number":number}),
    )?;
    if data["issue"].is_null() {
        return Err(format!("Issue #{number} was not found."));
    }
    let base = text(&data["defaultBranchRef"]["name"]);
    let refspec = format!("+refs/heads/{base}:refs/remotes/{}/{base}", here.remote);
    git(cwd, &["fetch", "--no-tags", &here.remote, &refspec])
        .map_err(|e| format!("Could not fetch {base}. {e}"))?;
    let title = text(&data["issue"]["title"]);
    let body: String = text(&data["issue"]["body"])
        .chars()
        .take(LOG_CHARS)
        .collect();
    Ok(json!({
        "branch": branch_name(number, &title),
        "base": format!("{}/{base}", here.remote),
        "text": format!(
            "Issue #{number}: {title}\nhttps://github.com/{}/issues/{number}\n\n{}",
            here.repo,
            body.trim()
        ).trim_end(),
    }))
}

#[test]
fn text_from_github_cannot_drive_a_terminal() {
    assert_eq!(
        clean("a\x1b[201~rm\r\n\x1b[31mred\x1b[0m\u{202e}\u{9b}x\tb"),
        "arm\nredx\tb"
    );
    assert_eq!(tail("añb", 2), "ñb");
    assert_eq!(uncolor("^[[36;1mset -e^[[0m [^[["), "set -e [^[[");
    assert_eq!(
        log_line("build\tRun tests\t2026-12-24T10:00:00.123Z error: no"),
        "error: no"
    );
}

#[test]
fn issue_branches_are_plain_names() {
    assert_eq!(
        branch_name(7, "Fix: the `login` page!"),
        "issue-7-fix-the-login-page"
    );
    assert_eq!(branch_name(7, "日本語"), "issue-7");
    assert!(branch_name(7, &"word ".repeat(40)).len() <= 48);
}
