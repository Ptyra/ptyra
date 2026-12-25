use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub fn ptyra_bin() -> PathBuf {
    std::env::var_os("PTYRA_TEST_SERVER")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/ptyra")
        })
}

pub fn install(socket: &str, name: &str, executable: &str) {
    // Install the binary Cargo built for this test, even with a stale release build.
    let from = crate::temp::dir().join(format!("package-{name}"));
    fs::create_dir_all(&from).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/extension.json"
    )))
    .unwrap();
    manifest.as_object_mut().unwrap().remove("build");
    let bin = manifest["run"][0].as_str().unwrap();
    fs::copy(executable, from.join(bin)).unwrap();
    fs::write(from.join("extension.json"), manifest.to_string()).unwrap();
    let account = account_of(socket);
    let attached = rpc_account(
        socket,
        "view.attach",
        &attach_params(socket),
        account.as_deref(),
    );
    let client = field(&attached, "id");
    let token = field(&attached, "token");
    let reply = rpc_account(
        socket,
        "extension.install",
        &format!(
            r#"{{"name":"{name}","from":"{}","client":"{client}","token":"{token}"}}"#,
            from.display()
        ),
        account.as_deref(),
    );
    assert!(!reply.contains("\"error\""), "{reply}");
    let start = Instant::now();
    // macOS scans each newly copied program before its first run, for a minute or more.
    while start.elapsed() < Duration::from_secs(300) {
        let listed = rpc_account(socket, "extension.list", "{}", account.as_deref());
        if listed.contains(&format!("\"name\":\"{name}\""))
            && listed.contains(if name == "window" {
                "\"installed\":true"
            } else {
                "\"state\":\"running\""
            })
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!(
        "{name} did not start: {}",
        rpc_account(socket, "extension.list", "{}", account.as_deref())
    );
}

fn account_of(socket: &str) -> Option<String> {
    let path = std::fs::canonicalize(format!("{socket}.pid"))
        .ok()?
        .with_file_name("account");
    let text = std::fs::read_to_string(path).ok()?;
    let name = text.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn attach_params(socket: &str) -> String {
    let secret = std::fs::read_to_string(
        std::fs::canonicalize(format!("{socket}.pid"))
            .unwrap()
            .with_file_name("view.secret"),
    )
    .unwrap();
    format!(r#"{{"secret":"{secret}"}}"#)
}

pub fn rpc_account(socket: &str, method: &str, params: &str, account: Option<&str>) -> String {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    if let Some(account) = account {
        writeln!(stream, r#"{{"account":"{account}"}}"#).unwrap();
        let mut hello = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut hello)
            .unwrap();
    }
    writeln!(
        stream,
        r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{params}}}"#
    )
    .unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line
}

fn field(text: &str, key: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(text).unwrap();
    value["result"][key].as_str().unwrap_or("").to_string()
}
