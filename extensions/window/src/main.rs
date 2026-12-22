//! Native window extension. `ptyra window` execs this binary.

use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod window;

fn main() -> ExitCode {
    window::open()
}

pub(crate) fn json_field(text: &str, key: &str) -> String {
    let pattern = format!("\"{key}\":\"");
    let Some(start) = text.find(&pattern) else {
        return String::new();
    };
    let start = start + pattern.len();
    let Some(end) = text[start..].find('"') else {
        return String::new();
    };
    text[start..start + end].to_string()
}

pub(crate) fn grid_path(pid: &str) -> PathBuf {
    env::var_os("PTYRA_GRID_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(format!("ptyra-{pid}.grid.sock"))
}

pub(crate) fn control_path() -> PathBuf {
    match env::var("PTYRA_SOCKET") {
        Ok(path) if !path.is_empty() => PathBuf::from(path),
        _ => PathBuf::from(format!("/tmp/ptyra-{}.sock", std::process::id())),
    }
}

pub(crate) enum HistoryTone {
    Failed,
    Running,
    Ok,
    Dim,
}

pub(crate) fn history_tone(line: &str) -> HistoryTone {
    if line.contains("  failed ") {
        HistoryTone::Failed
    } else if line.contains("  running") {
        HistoryTone::Running
    } else if line.contains("  exit 0") || line.contains("  done") {
        HistoryTone::Ok
    } else {
        HistoryTone::Dim
    }
}

pub(crate) struct Rpc {
    view: Option<(String, String)>,
    write: UnixStream,
    read: BufReader<UnixStream>,
}

impl Rpc {
    pub(crate) fn connect(socket: &Path) -> io::Result<Self> {
        let stream = UnixStream::connect(socket)?;
        stream.set_read_timeout(Some(std::time::Duration::from_secs(2)))?;
        let read = BufReader::new(stream.try_clone()?);
        Ok(Self {
            write: stream,
            view: None,
            read,
        })
    }

    pub(crate) fn attach(
        &mut self,
        socket: &Path,
        mut params: serde_json::Value,
    ) -> io::Result<String> {
        let pid = fs::canonicalize(format!("{}.pid", socket.display()))?;
        params["secret"] = fs::read_to_string(pid.with_file_name("view.secret"))?.into();
        let reply = self.call("view.attach", &params.to_string())?;
        if json_field(&reply, "token").is_empty() {
            if json_field(&reply, "data") == "pane_origin" {
                return Err(io::Error::other(
                    "views cannot attach from inside a ptyra pane. Run this from another terminal",
                ));
            }
            return Err(io::Error::other("view rejected"));
        }
        Ok(reply)
    }

    /// This connection lasts as long as the window, which is how the server knows it runs.
    /// A window run from a build, with nothing installed, is refused and still works.
    pub(crate) fn register(&mut self, socket: &Path) {
        let secret = fs::canonicalize(format!("{}.pid", socket.display()))
            .and_then(|pid| fs::read_to_string(pid.with_file_name("view.secret")));
        if let Ok(secret) = secret {
            let params = serde_json::json!({"name":"window","methods":[],"secret":secret});
            let _ = self.call("extension.register", &params.to_string());
        }
    }

    pub(crate) fn call(&mut self, method: &str, params: &str) -> io::Result<String> {
        let authenticated;
        let params = if matches!(
            method,
            "view.focus" | "view.input" | "view.answer" | "view.click" | "view.appearance"
        ) {
            let (client, token) = self
                .view
                .as_ref()
                .ok_or_else(|| io::Error::other("view not attached"))?;
            let mut value: serde_json::Value = serde_json::from_str(params)?;
            value["client"] = client.as_str().into();
            value["token"] = token.as_str().into();
            authenticated = value.to_string();
            &authenticated
        } else {
            params
        };
        writeln!(
            self.write,
            "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":{method:?},\"params\":{params}}}"
        )?;
        self.write.flush()?;
        let mut line = String::new();
        loop {
            line.clear();
            match self.read.read_line(&mut line) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "server closed",
                    ))
                }
                Ok(_) => return Ok(line.trim_end().to_string()),
                Err(err) if err.kind() == io::ErrorKind::TimedOut => continue,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => continue,
                Err(err) => return Err(err),
            }
        }
    }
}
