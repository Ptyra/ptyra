//! Starts a view extension for the person at an app window.
use std::{
    io::{BufRead, BufReader, Error, Read, Result},
    process::{Command, Stdio},
    thread,
};

/// Starts an installed, enabled view extension. Returns the browser terminal's private
/// link, or an empty string for a view with a window of its own.
#[cfg(unix)]
pub fn open_extension(loc: &crate::Location, name: &str) -> Result<String> {
    use ptyra::extensions;
    if !extensions::valid_name(name) {
        return Err(Error::other("Invalid extension name"));
    }
    if !extensions::load_state(&loc.state)
        .get(name)
        .is_some_and(|item| item.enabled)
    {
        return Err(Error::other(format!("{name} is not installed and enabled")));
    }
    let dir = extensions::installed_dir(&loc.state, name);
    let manifest = extensions::read_manifest(&dir).map_err(Error::other)?;
    if manifest.kind != "view" {
        return Err(Error::other(format!("{name} runs in the server")));
    }
    let mut command = Command::new(dir.join(&manifest.run[0]));
    command
        .args(&manifest.run[1..])
        .current_dir(&dir)
        .env("PTYRA_SOCKET", &loc.control)
        .env("PTYRA_GRID_DIR", &loc.grid_dir);
    launch(command, name)
}

pub fn launch(mut command: Command, name: &str) -> Result<String> {
    let browser = name == "browser";
    if browser {
        command.arg("--tailnet");
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut link = String::new();
    if browser {
        out.read_line(&mut link)?;
    }
    // Drains the output and reaps the process when it exits.
    thread::spawn(move || {
        let _ = std::io::copy(&mut out.by_ref(), &mut std::io::sink());
        let _ = child.wait();
    });
    if browser && link.is_empty() {
        return Err(Error::other("The browser terminal did not start"));
    }
    Ok(link)
}
