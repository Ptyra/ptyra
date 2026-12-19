use std::{
    env,
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
pub fn login_env() -> Vec<(String, String)> {
    let fallback = || env::vars().collect();
    let Some(shell) = env::var_os("SHELL") else {
        return fallback();
    };
    let Ok(child) = Command::new(shell)
        .args(["-l", "-c", "env"])
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return fallback();
    };
    let pid = child.id();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(out)) if out.status.success() => {
            let vars: Vec<_> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|line| line.split_once('='))
                .filter(|(k, _)| !k.is_empty() && !k.contains(char::is_whitespace))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect();
            if vars.is_empty() {
                fallback()
            } else {
                vars
            }
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
            fallback()
        }
        _ => fallback(),
    }
}
