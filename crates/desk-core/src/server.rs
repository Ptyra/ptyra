#[cfg(unix)]
use crate::login_env;
#[cfg(windows)]
pub(crate) use crate::wsl::Stream;
use crate::Location;
use serde_json::{json, Value};
#[cfg(unix)]
pub(crate) use std::os::unix::net::UnixStream as Stream;
use std::time::Duration;
#[cfg(unix)]
use std::{
    env, fs, io,
    os::unix::{fs::DirBuilderExt, net::UnixStream, process::CommandExt},
    process::{Command, Stdio},
    thread,
    time::Instant,
};
use std::{
    io::{BufRead, BufReader, Error, ErrorKind, Result, Write},
    path::Path,
};
#[derive(Debug, PartialEq)]
pub enum Start {
    Attached,
    Started,
    Refused(String),
    Mismatch { server: u32, app: u32 },
}
pub(crate) const PROTO: u32 = 1;
#[cfg(unix)]
fn validate(path: &Path) -> Result<()> {
    let limit = if cfg!(target_os = "macos") { 104 } else { 108 };
    if path.as_os_str().len() >= limit {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!(
                "Unix socket path too long (maximum {} bytes): {}",
                limit - 1,
                path.display()
            ),
        ));
    }
    Ok(())
}
pub(crate) fn grid(
    loc: &Location,
    mut hello: Value,
) -> Result<(BufReader<Stream>, u32, Option<String>)> {
    #[cfg(unix)]
    let mut socket = {
        let pid = fs::read_to_string(loc.control.with_added_extension("pid"))?;
        let pid = pid.trim().parse::<u32>().map_err(Error::other)?;
        let path = loc.grid_dir.join(format!("ptyra-{pid}.grid.sock"));
        validate(&path)?;
        UnixStream::connect(path)?
    };
    #[cfg(windows)]
    let mut socket = Stream::connect(&loc.control)?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    hello["proto"] = PROTO.into();
    hello["caps"] = json!([]);
    #[cfg(unix)]
    if let Ok(account) = fs::read_to_string(loc.state.join("account")) {
        hello["principal"] = account.trim().into()
    }
    writeln!(socket, "{hello}")?;
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "grid hello rejected",
        ));
    }
    let welcome: Value = serde_json::from_str(&line)?;
    match welcome["error"].as_str() {
        // The server speaks another proto and does not say which: 0 is unknown.
        Some("ProtocolMismatch") => return Ok((reader, 0, None)),
        Some(error) => {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!("grid hello rejected: {error}"),
            ))
        }
        None => {}
    }
    let proto = serde_json::from_value(welcome["proto"].clone())?;
    Ok((
        reader,
        proto,
        welcome["server_version"].as_str().map(String::from),
    ))
}
#[cfg(windows)]
pub fn find_or_start(loc: &Location, _: &Path) -> Result<Start> {
    match grid(loc, json!({}))? {
        (_, PROTO, _) => Ok(Start::Attached),
        (_, server, _) => Ok(Start::Mismatch { server, app: PROTO }),
    }
}

#[cfg(unix)]
pub fn find_or_start(loc: &Location, ptyra: &Path) -> Result<Start> {
    validate(&loc.control)?;
    let start = match UnixStream::connect(&loc.control) {
        Ok(_) => Start::Attached,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
            for path in [&loc.grid_dir, &loc.state] {
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(path)
                    .map_err(|e| {
                        Error::new(e.kind(), format!("cannot create {}: {e}", path.display()))
                    })?
            }
            let mut cmd = Command::new(ptyra);
            cmd.arg("serve")
                .env_clear()
                .envs(login_env())
                .env("PTYRA_SOCKET", &loc.control)
                .env("PTYRA_GRID_DIR", &loc.grid_dir)
                .env("PTYRA_STATE", &loc.state)
                .current_dir(env::var_os("HOME").ok_or_else(|| Error::other("HOME missing"))?)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            unsafe {
                cmd.pre_exec(|| {
                    if libc::setsid() == -1 {
                        Err(io::Error::last_os_error())
                    } else {
                        Ok(())
                    }
                });
            }
            let mut child = cmd.spawn()?;
            thread::spawn(move || {
                let _ = child.wait();
            });
            Start::Started
        }
        Err(e) => return Err(e),
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match UnixStream::connect(&loc.control).and_then(|_| grid(loc, json!({}))) {
            Ok((_, PROTO, _)) => return Ok(start),
            Ok((_, server, _)) => return Ok(Start::Mismatch { server, app: PROTO }),
            Err(e)
                // The server listens before it can answer, so a hello can also time out.
                if matches!(
                    e.kind(),
                    ErrorKind::NotFound
                        | ErrorKind::ConnectionRefused
                        | ErrorKind::WouldBlock
                        | ErrorKind::TimedOut
                ) && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(20))
            }
            Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                return Ok(Start::Refused(e.to_string()))
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(unix)]
pub fn stop_server(loc: &Location) -> Result<()> {
    use std::os::fd::AsRawFd;
    let socket = UnixStream::connect(&loc.control)?;
    #[cfg(target_os = "macos")]
    let (level, option, mut peer) = (libc::SOL_LOCAL, libc::LOCAL_PEERPID, 0i32);
    #[cfg(target_os = "linux")]
    let (level, option, mut peer) = (
        libc::SOL_SOCKET,
        libc::SO_PEERCRED,
        libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        },
    );
    let size = size_of_val(&peer) as libc::socklen_t;
    let mut len = size;
    if unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            level,
            option,
            std::ptr::addr_of_mut!(peer).cast(),
            &mut len,
        )
    } != 0
    {
        return Err(Error::last_os_error());
    }
    #[cfg(target_os = "macos")]
    let pid = peer;
    #[cfg(target_os = "linux")]
    let pid = peer.pid;
    if len != size || pid <= 1 || pid as u32 == std::process::id() {
        return Err(Error::other("Invalid server process"));
    }
    if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
        return Err(Error::last_os_error());
    }
    // The process, not its socket: it saves the panes before it exits, and the next server reads them.
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
        if unsafe { libc::kill(pid, 0) } != 0 {
            return Ok(());
        }
    }
    Err(Error::new(
        ErrorKind::TimedOut,
        "Timed out waiting for the server to stop",
    ))
}
