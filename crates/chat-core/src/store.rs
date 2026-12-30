//! Credential store and private file writer.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(bytes)?;
    }
    fs::rename(tmp, path)?;
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn credential(service: &str, account: &str, change: Option<&str>) -> std::io::Result<String> {
    const TOOL: &str = "/usr/bin/security";
    let out = match change {
        None => Command::new(TOOL)
            .args(["find-generic-password", "-s", service, "-a", account, "-w"])
            .stderr(Stdio::null())
            .output()?,
        Some("") => {
            let out = Command::new(TOOL)
                .args(["delete-generic-password", "-s", service, "-a", account])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .output()?;
            if out.status.code() == Some(44) {
                return Ok(String::new());
            }
            out
        }
        Some(key) => {
            let quote = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
            let mut child = Command::new(TOOL)
                .arg("-i")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            child.stdin.take().unwrap().write_all(
                format!(
                    "add-generic-password -U -s \"{}\" -a \"{}\" -w \"{}\"\n",
                    quote(service),
                    quote(account),
                    quote(key)
                )
                .as_bytes(),
            )?;
            child.wait_with_output()?
        }
    };
    if !out.status.success() {
        return Err(std::io::Error::other("Keychain unavailable"));
    }
    let text = String::from_utf8(out.stdout).map_err(std::io::Error::other)?;
    Ok(text.strip_suffix('\n').unwrap_or(&text).into())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn credential(service: &str, account: &str, change: Option<&str>) -> std::io::Result<String> {
    let mut cmd = Command::new("secret-tool");
    match change {
        Some("") => cmd.arg("clear"),
        Some(_) => cmd.args(["store", "--label=Ptyra"]),
        None => cmd.arg("lookup"),
    };
    let mut child = cmd
        .args(["service", service, "account", account])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    if let Some(key) = change {
        child.stdin.take().unwrap().write_all(key.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(std::io::Error::other("Credential store unavailable"));
    }
    Ok(String::from_utf8(out.stdout)
        .map_err(std::io::Error::other)?
        .trim_end()
        .into())
}
