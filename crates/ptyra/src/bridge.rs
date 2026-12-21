//! One stdio process per desktop connection. The first line is either the
//! existing grid hello or a control request. Grid output after Welcome is binary.
use super::{ensure_server, peer_uid};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, BufRead, BufReader, Error, Read, Write},
    net::Shutdown,
    os::unix::{fs::DirBuilderExt, net::UnixStream},
    process::Command,
    thread,
};

pub fn run() -> io::Result<()> {
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        return Ok(());
    }
    let mut first: Value = serde_json::from_str(&line)?;
    let runtime = ptyra::desktop_runtime_dir();
    let state = ptyra::desktop_state_dir();
    let control = runtime.join("ptyra.sock");
    for dir in [&runtime, &state] {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    let mut server = Command::new(env::current_exe()?);
    server
        .env("PTYRA_GRID_DIR", &runtime)
        .env("PTYRA_STATE", &state)
        .current_dir(env::var_os("HOME").ok_or_else(|| Error::other("HOME missing"))?);
    ensure_server(&control, 24, 80, server);

    let grid = first.get("proto").is_some();
    let path = if grid {
        let pid = fs::read_to_string(control.with_added_extension("pid"))?;
        let pid = pid.trim().parse::<u32>().map_err(Error::other)?;
        runtime.join(format!("ptyra-{pid}.grid.sock"))
    } else {
        control
    };
    let mut socket = UnixStream::connect(path)?;
    if peer_uid(&socket) != Some(unsafe { libc::geteuid() }) {
        return Err(Error::other("unexpected server owner"));
    }
    match fs::read_to_string(state.join("account")) {
        Ok(account) if grid => first["principal"] = account.trim().into(),
        Ok(account) => {
            writeln!(socket, "{}", json!({"account":account.trim()}))?;
            let mut ack = String::new();
            BufReader::new(&socket).read_line(&mut ack)?;
            if serde_json::from_str::<Value>(&ack)?["account"] != account.trim() {
                return Err(Error::other("account rejected"));
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    if !grid && first["method"] == "view.attach" {
        if !first["params"].is_null() && !first["params"].is_object() {
            return Err(Error::other("invalid attach parameters"));
        }
        first["params"]["secret"] = fs::read_to_string(state.join("view.secret"))?.into();
    }
    writeln!(socket, "{first}")?;
    let mut writer = socket.try_clone()?;
    thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut writer);
        let _ = writer.shutdown(Shutdown::Write);
    });
    let mut out = io::stdout().lock();
    let mut buf = [0; 16384];
    loop {
        let n = socket.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        out.write_all(&buf[..n])?;
        out.flush()?;
    }
}
