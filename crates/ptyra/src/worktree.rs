use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn add(cwd: &Path, branch: &str) -> Option<PathBuf> {
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(cwd)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .ok()?;
        out.status.success().then_some(out.stdout)
    };
    if branch.starts_with('-') || branch == "HEAD" || branch.contains("@{") {
        return None;
    }
    let reference = format!("refs/heads/{branch}");
    git(&["check-ref-format", &reference])?;
    let top = String::from_utf8(git(&["rev-parse", "--show-toplevel"])?).ok()?;
    let repo = Path::new(top.strip_suffix('\n')?);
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
