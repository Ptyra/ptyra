use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn add(cwd: &Path, branch: &str) -> Option<PathBuf> {
    let run = |args: &[&str]| {
        Command::new("git")
            .current_dir(cwd)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env("GIT_TERMINAL_PROMPT", "0")
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.fsmonitor=false",
            ])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .ok()
    };
    let git = |args: &[&str]| {
        let out = run(args)?;
        out.status.success().then_some(out.stdout)
    };
    if branch.starts_with('-') || branch == "HEAD" || branch.contains("@{") {
        return None;
    }
    let reference = format!("refs/heads/{branch}");
    git(&["check-ref-format", &reference])?;
    // Only the repository's own config is untrusted: a global filter (git lfs) is the user's.
    // Only exit 1 means no matching keys. Config read errors must also reject.
    let filters = Command::new("git")
        .current_dir(cwd)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["config", "--name-only", "--get-regexp", r"^filter\."])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if filters.status.code() != Some(1) || !filters.stdout.is_empty() {
        return None;
    }
    let common = String::from_utf8(git(&[
        "rev-parse",
        "--path-format=absolute",
        "--git-common-dir",
    ])?)
    .ok()?;
    let dir = Path::new(common.strip_suffix('\n')?);
    if dir.file_name()? != ".git" {
        return None;
    }
    let repo = dir.parent()?;
    let mut path = repo.with_file_name(format!("{}.worktrees", repo.file_name()?.to_str()?));
    // A nested branch must never follow a symlink out of the worktree directory.
    for part in branch.split('/') {
        if path.is_symlink() || path.join(".git").exists() {
            return None;
        }
        path.push(part);
    }
    if path.symlink_metadata().is_ok() {
        return None;
    }
    let dest = path.to_str()?;
    if git(&["show-ref", "--verify", "--quiet", &reference]).is_some() {
        git(&["worktree", "add", "--", dest, branch])?;
    } else {
        git(&["worktree", "add", "-b", branch, "--", dest, "HEAD"])?;
    }
    Some(path)
}

#[test]
fn sibling_worktrees_and_filter_rejection() {
    let base = std::env::temp_dir().join(crate::random_hex(16).unwrap());
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        assert!(Command::new("git")
            .current_dir(&repo)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "core.hooksPath=/dev/null"
            ])
            .args(args)
            .output()
            .unwrap()
            .status
            .success());
    };
    git(&["init"]);
    git(&["commit", "--allow-empty", "-m", "initial"]);
    let first = add(&repo, "first").unwrap();
    let second = add(&first, "second").unwrap();
    assert_eq!(
        second,
        base.canonicalize().unwrap().join("repo.worktrees/second")
    );
    let global = base.join("global.gitconfig");
    std::fs::write(&global, "[filter \"lfs\"]\n\tsmudge = cat\n").unwrap();
    std::env::set_var("GIT_CONFIG_GLOBAL", &global);
    let lfs = add(&repo, "lfs");
    std::env::remove_var("GIT_CONFIG_GLOBAL");
    assert!(lfs.is_some(), "a global filter must not block a worktree");
    git(&["config", "filter.x.smudge", "cat"]);
    assert!(add(&repo, "filtered").is_none());
    assert!(!base.join("repo.worktrees/filtered").exists());
    std::fs::remove_dir_all(base).unwrap();
}
