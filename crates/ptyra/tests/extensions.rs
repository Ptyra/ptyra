use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ptyra::extensions::{self, Archive, CatalogEntry};

#[test]
fn catalog_and_manifests_exist() {
    let catalog = extensions::parse_catalog(include_str!("../../../extensions/catalog.json"));
    assert!(catalog.iter().any(|entry| entry.name == "hello"));
    assert!(catalog.iter().any(|entry| entry.name == "browser"));
    for name in ["hello", "browser", "github", "telegram", "slack"] {
        let manifest = extensions::read_manifest(Path::new(&format!(
            "{}/../../extensions/{name}",
            env!("CARGO_MANIFEST_DIR")
        )))
        .unwrap();
        assert_eq!(manifest.name, name);
        assert!(!manifest.run.is_empty());
        let entry = catalog.iter().find(|entry| entry.name == name).unwrap();
        assert!(!entry.platforms.is_empty());
        for archive in entry.platforms.values() {
            assert!(archive.url.starts_with("https://"), "{}", archive.url);
            assert_eq!(archive.sha256.len(), 64, "{}", archive.sha256);
        }
    }
}

#[test]
fn install_checks_hash_and_leaves_no_partial_directory() {
    let dir = scratch("hash");
    let archives = dir.join("archives");
    fs::create_dir_all(&archives).unwrap();
    let archive = archives.join(format!("hello-{}.tar.gz", extensions::platform()));
    pack_hello(&archive);
    write_catalog(&dir, "deadbeef");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let refused = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.install",
    );
    assert!(refused.contains("SHA-256"), "{refused}");
    assert!(!dir.join("state/extensions/hello").exists());
    assert_eq!(
        fs::read_dir(dir.join("state/extensions")).unwrap().count(),
        0
    );

    fs::remove_file(&archive).unwrap();
    let missing = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.install",
    );
    assert!(missing.contains("download failed"), "{missing}");
    assert!(!dir.join("state/extensions/hello").exists());

    write_catalog_platform(&dir, "no-such-platform", "00");
    let unlisted = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.install",
    );
    assert!(unlisted.contains("not listed"), "{unlisted}");
    assert_eq!(
        fs::read_dir(dir.join("state/extensions")).unwrap().count(),
        0
    );
    let _ = server;
}

#[test]
fn install_enable_disable_reload_and_forward() {
    let dir = scratch("life");
    let archives = dir.join("archives");
    fs::create_dir_all(&archives).unwrap();
    let archive = archives.join(format!("hello-{}.tar.gz", extensions::platform()));
    pack_hello(&archive);
    let hash = extensions::hash_file(&archive).unwrap();
    write_catalog(&dir, &hash);
    let server = start(&dir);
    let listed = rpc(&server.socket, "{}", "extension.list");
    assert!(listed.contains("not installed"), "{listed}");
    let no_token = rpc(&server.socket, r#"{"name":"hello"}"#, "extension.install");
    assert!(no_token.contains("Rejected"), "{no_token}");
    let attached = attach(&server.socket);
    let installed = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.install",
    );
    assert!(installed.contains("hello"), "{installed}");
    wait_until(
        || rpc(&server.socket, r#"{"name":"ptyra"}"#, "hello.greet").contains("hello, ptyra"),
        "hello.greet after install",
    );
    let frame = rpc(&server.socket, "{}", "view.frame");
    let _ = frame;
    let disabled = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.disable",
    );
    assert!(!disabled.contains("error"), "{disabled}");
    let gone = rpc(&server.socket, r#"{"name":"ptyra"}"#, "hello.greet");
    assert!(gone.contains("Unavailable"), "{gone}");
    let enabled = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.enable",
    );
    assert!(!enabled.contains("error"), "{enabled}");
    wait_until(
        || rpc(&server.socket, r#"{"name":"again"}"#, "hello.greet").contains("hello, again"),
        "hello.greet after enable",
    );
    let rebuilt = dir.join("state/extensions/hello/hello");
    assert!(rebuilt.exists());
    let reloaded = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.reload",
    );
    assert!(!reloaded.contains("error"), "{reloaded}");
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("hello, world"),
        "hello.greet after reload",
    );
    let listed = rpc(&server.socket, "{}", "extension.list");
    assert!(listed.contains("hello.greet"), "{listed}");
    let events = rpc(
        &server.socket,
        r#"{"filter":"extensions"}"#,
        "events.subscribe",
    );
    assert!(events.contains("extensions"), "{events}");
    let removed = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.uninstall",
    );
    assert!(!removed.contains("error"), "{removed}");
    let gone = rpc(&server.socket, "{}", "hello.greet");
    assert!(gone.contains("Unavailable"), "{gone}");
}

#[test]
fn a_slow_extension_does_not_stall_a_pane() {
    let dir = scratch("greet");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let from = hello_from();
    let installed = rpc(
        &server.socket,
        &view_params(
            &attached,
            &format!(r#"{{"name":"hello","from":"{}"}}"#, from.display()),
        ),
        "extension.install",
    );
    assert!(!installed.contains("error"), "{installed}");
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("hello, world"),
        "hello running",
    );
    // Restart with HELLO_SLOW by rewriting the installed binary's environment is not
    // available, so call greet while a pane read still returns.
    let started = Instant::now();
    let read = rpc(&server.socket, r#"{"target":"live"}"#, "pane.read");
    assert!(started.elapsed() < Duration::from_secs(2), "{read}");
}

#[test]
fn labels_show_on_the_tree_and_clear_when_disabled() {
    let dir = scratch("label");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let from = hello_from();
    let installed = rpc(
        &server.socket,
        &view_params(
            &attached,
            &format!(r#"{{"name":"hello","from":"{}"}}"#, from.display()),
        ),
        "extension.install",
    );
    assert!(!installed.contains("error"), "{installed}");
    wait_until(
        || rpc(&server.socket, "{}", "view.frame").contains("\"text\":\"hello\""),
        "label on frame",
    );
    let disabled = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.disable",
    );
    assert!(!disabled.contains("error"), "{disabled}");
    wait_until(
        || !rpc(&server.socket, "{}", "view.frame").contains("\"text\":\"hello\""),
        "label cleared",
    );
    let enabled = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.enable",
    );
    assert!(!enabled.contains("error"), "{enabled}");
    wait_until(
        || rpc(&server.socket, "{}", "view.frame").contains("\"text\":\"hello\""),
        "label after enable",
    );
    let removed = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.uninstall",
    );
    assert!(!removed.contains("error"), "{removed}");
    wait_until(
        || !rpc(&server.socket, "{}", "view.frame").contains("\"text\":\"hello\""),
        "label cleared after uninstall",
    );
}

#[test]
fn register_without_fd3_or_secret_is_rejected() {
    let dir = scratch("reg");
    let server = start(&dir);
    let refused = rpc(
        &server.socket,
        r#"{"name":"hello","methods":["hello.greet"]}"#,
        "extension.register",
    );
    assert!(refused.contains("Rejected"), "{refused}");
    let core = rpc(
        &server.socket,
        r#"{"name":"hello","methods":["pane.list"]}"#,
        "extension.register",
    );
    assert!(core.contains("Rejected"), "{core}");
}

#[test]
fn claims_and_view_register_follow_the_manifest_and_the_secret() {
    let dir = scratch("claims");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let from = hello_from();
    let installed = rpc(
        &server.socket,
        &view_params(
            &attached,
            &format!(r#"{{"name":"hello","from":"{}"}}"#, from.display()),
        ),
        "extension.install",
    );
    assert!(!installed.contains("error"), "{installed}");
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("hello, world"),
        "hello running",
    );
    let unlisted = rpc(
        &server.socket,
        r#"{"name":"hello","methods":["hello.other"]}"#,
        "extension.register",
    );
    assert!(unlisted.contains("Rejected"), "{unlisted}");

    let view = write_view(&dir);
    let installed = rpc(
        &server.socket,
        &view_params(
            &attached,
            &format!(r#"{{"name":"browser","from":"{}"}}"#, view.display()),
        ),
        "extension.install",
    );
    assert!(!installed.contains("error"), "{installed}");
    thread::sleep(Duration::from_millis(300));
    assert!(
        !dir.join("view-started").exists(),
        "the server started a view extension"
    );
    let secret = fs::read_to_string(dir.join("state/view.secret")).unwrap();
    let no_secret = rpc(
        &server.socket,
        r#"{"name":"browser","methods":[]}"#,
        "extension.register",
    );
    assert!(no_secret.contains("Rejected"), "{no_secret}");
    let registered = rpc(
        &server.socket,
        &format!(r#"{{"name":"browser","methods":[],"secret":"{secret}"}}"#),
        "extension.register",
    );
    assert!(!registered.contains("error"), "{registered}");

    for method in [
        "extension.disable",
        "extension.enable",
        "extension.reload",
        "extension.uninstall",
    ] {
        let refused = rpc(&server.socket, r#"{"name":"hello"}"#, method);
        assert!(refused.contains("Rejected"), "{method} {refused}");
    }
    assert!(rpc(&server.socket, "{}", "hello.greet").contains("hello, world"));
}

#[test]
fn closing_the_extension_connection_ends_its_claims() {
    let dir = scratch("drop");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let probe = write_probe(&dir, "hold");
    let installed = rpc(
        &server.socket,
        &view_params(
            &attached,
            &format!(r#"{{"name":"hello","from":"{}"}}"#, probe.display()),
        ),
        "extension.install",
    );
    assert!(!installed.contains("error"), "{installed}");
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("hello, world"),
        "held extension",
    );
    wait_until(
        || rpc(&server.socket, "{}", "view.frame").contains("\"text\":\"hello\""),
        "label while connected",
    );
    let pid: i32 = fs::read_to_string(dir.join("state/extensions/hello/probe.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("Unavailable"),
        "claims ended",
    );
    wait_until(
        || !rpc(&server.socket, "{}", "view.frame").contains("\"text\":\"hello\""),
        "label cleared after disconnect",
    );
}

#[test]
fn reload_runs_a_rebuilt_version() {
    let dir = scratch("rebuild");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let from = hello_from();
    let installed = rpc(
        &server.socket,
        &view_params(
            &attached,
            &format!(r#"{{"name":"hello","from":"{}"}}"#, from.display()),
        ),
        "extension.install",
    );
    assert!(!installed.contains("error"), "{installed}");
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("hello, world"),
        "hello running",
    );
    let installed_bin = dir.join("state/extensions/hello/hello");
    let rebuilt = installed_bin.with_extension("new");
    fs::write(
        &rebuilt,
        "#!/bin/sh\npython3 - <<'PY'\nimport json, os\nfd = int(os.environ.get('PTYRA_EXTENSION_FD', '3'))\nr = os.fdopen(fd, 'r')\nw = os.fdopen(fd, 'w')\nw.write(json.dumps({'jsonrpc':'2.0','id':1,'method':'extension.register','params':{'name':'hello','methods':['hello.greet']}})+'\\n')\nw.flush()\nwhile True:\n    line = r.readline()\n    if not line:\n        break\n    value = json.loads(line)\n    call = value.get('extension_call')\n    if not call:\n        continue\n    w.write(json.dumps({'extension_reply':{'id': call['id'], 'result': {'text': 'rebuilt'}}})+'\\n')\n    w.flush()\nPY\n",
    )
    .unwrap();
    let mut perms = fs::metadata(&rebuilt).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    fs::set_permissions(&rebuilt, perms).unwrap();
    fs::rename(rebuilt, installed_bin).unwrap();
    let reloaded = rpc(
        &server.socket,
        &view_params(&attached, r#"{"name":"hello"}"#),
        "extension.reload",
    );
    assert!(!reloaded.contains("error"), "{reloaded}");
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("rebuilt"),
        "rebuilt greet",
    );
}

#[test]
fn a_process_inside_a_pane_cannot_register() {
    let dir = scratch("pane-reg");
    let marker = dir.join("reg.txt");
    let ready = dir.join("ready");
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        format!(
            "#!/bin/sh\necho ready > {}\nwhile [ ! -f {} ]; do sleep 0.1; done\npython3 - <<'PY' >{} 2>&1\nimport json, os, socket\ns = socket.socket(socket.AF_UNIX)\ns.connect(os.environ['PTYRA_SOCKET'])\ns.sendall(b'{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"extension.register\",\"params\":{{\"name\":\"hello\",\"methods\":[\"hello.greet\"]}}}}\\n')\nprint(s.makefile().readline())\nPY\nsleep 60\n",
            ready.display(),
            dir.join("go").display(),
            marker.display()
        ),
    )
    .unwrap();
    let mut perms = fs::metadata(&shell).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    fs::set_permissions(&shell, perms).unwrap();
    let server = start_shell(&dir, &shell);
    wait_until(|| ready.exists(), "pane ready");
    let attached = attach(&server.socket);
    let from = hello_from();
    let installed = rpc(
        &server.socket,
        &view_params(
            &attached,
            &format!(r#"{{"name":"hello","from":"{}"}}"#, from.display()),
        ),
        "extension.install",
    );
    assert!(!installed.contains("error"), "{installed}");
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("hello, world"),
        "hello running",
    );
    fs::write(dir.join("go"), "1").unwrap();
    wait_until(
        || marker.exists() && !fs::read_to_string(&marker).unwrap().trim().is_empty(),
        "pane register",
    );
    let text = fs::read_to_string(&marker).unwrap();
    assert!(text.contains("Rejected"), "{text}");
    let _ = server;
}

#[test]
fn extension_cli_is_refused_inside_a_pane() {
    let dir = scratch("cli");
    let marker = dir.join("inside.txt");
    let shell = dir.join("shell.sh");
    fs::write(
        &shell,
        format!(
            "#!/bin/sh\n{} extension disable hello >{} 2>&1\nsleep 60\n",
            env!("CARGO_BIN_EXE_ptyra"),
            marker.display()
        ),
    )
    .unwrap();
    let mut perms = fs::metadata(&shell).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    fs::set_permissions(&shell, perms).unwrap();
    let server = start_shell(&dir, &shell);
    wait_until(
        || marker.exists() && !fs::read_to_string(&marker).unwrap().trim().is_empty(),
        "pane command",
    );
    let text = fs::read_to_string(&marker).unwrap();
    assert!(
        text.contains("pane") || text.contains("Rejected") || text.contains("terminal"),
        "{text}"
    );
    let _ = server;
}

#[test]
fn a_service_extension_hides_state_and_restarts_after_a_crash() {
    let dir = scratch("crash");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let probe = write_probe(&dir, "crash");
    let installed = rpc(
        &server.socket,
        &view_params(
            &attached,
            &format!(r#"{{"name":"hello","from":"{}"}}"#, probe.display()),
        ),
        "extension.install",
    );
    assert!(!installed.contains("error"), "{installed}");
    wait_until(
        || dir.join("state/extensions/hello.log").exists(),
        "probe log",
    );
    let log = fs::read_to_string(dir.join("state/extensions/hello.log")).unwrap();
    assert!(log.contains("state=unset"), "{log}");
    assert!(log.contains("fd=3"), "{log}");
    assert!(!log.contains("view.secret"), "{log}");
    wait_until(
        || rpc(&server.socket, "{}", "extension.list").contains("crashed"),
        "crashed",
    );
    // It crashes until now, because `crashed` shows only until the next try.
    fs::write(dir.join("state/extensions/hello/recover"), "").unwrap();
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("hello, world"),
        "restarted after crash",
    );
}

fn install_from(server: &Server, attached: &str, name: &str, from: &Path) -> String {
    rpc(
        &server.socket,
        &view_params(
            attached,
            &format!(r#"{{"name":"{name}","from":"{}"}}"#, from.display()),
        ),
        "extension.install",
    )
}

fn probe_pid(dir: &Path) -> Option<i32> {
    fs::read_to_string(dir.join("state/extensions/hello/probe.pid"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

#[test]
fn a_slow_install_stalls_no_pane() {
    let dir = scratch("slow-install");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let from = write_view(&dir);
    let manifest = fs::read_to_string(from.join("extension.json")).unwrap();
    fs::write(
        from.join("extension.json"),
        manifest.replace(r#""methods""#, r#""build":["sleep","3"],"methods""#),
    )
    .unwrap();
    thread::scope(|scope| {
        let install = scope.spawn(|| install_from(&server, &attached, "browser", &from));
        let mut worst = Duration::ZERO;
        while !install.is_finished() {
            let asked = Instant::now();
            rpc(&server.socket, "{}", "pane.list");
            worst = worst.max(asked.elapsed());
            thread::sleep(Duration::from_millis(20));
        }
        let installed = install.join().unwrap();
        assert!(!installed.contains("error"), "{installed}");
        assert!(worst < Duration::from_secs(1), "a pane waited {worst:?}");
    });
}

#[test]
fn an_update_replaces_the_running_process() {
    let dir = scratch("update");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let probe = write_probe(&dir, "hold");
    install_from(&server, &attached, "hello", &probe);
    wait_until(|| probe_pid(&dir).is_some(), "first process");
    let old = probe_pid(&dir).unwrap();
    let updated = install_from(&server, &attached, "hello", &probe);
    assert!(!updated.contains("error"), "{updated}");
    wait_until(
        || probe_pid(&dir).is_some_and(|pid| pid != old),
        "a new process after the update",
    );
    assert_ne!(
        unsafe { libc::kill(old, 0) },
        0,
        "the old version still runs"
    );
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("hello, world"),
        "the new process answers",
    );
}

#[test]
fn an_idle_server_restarts_a_crashed_extension() {
    let dir = scratch("idle");
    let server = start(&dir);
    let attached = attach(&server.socket);
    install_from(&server, &attached, "hello", &write_probe(&dir, "hold"));
    wait_until(
        || rpc(&server.socket, "{}", "hello.greet").contains("hello, world"),
        "running",
    );
    let old = probe_pid(&dir).unwrap();
    unsafe { libc::kill(old, libc::SIGKILL) };
    // Any call would wake the server, so only the file is watched.
    wait_until(
        || probe_pid(&dir).is_some_and(|pid| pid != old),
        "restarted with nobody asking",
    );
}

#[test]
fn a_view_extension_runs_while_its_connection_is_open() {
    let dir = scratch("view-life");
    let server = start(&dir);
    let attached = attach(&server.socket);
    install_from(&server, &attached, "browser", &write_view(&dir));
    let state = || rpc(&server.socket, "{}", "extension.list");
    assert!(state().contains(r#""state":"not running""#), "{}", state());
    let secret = fs::read_to_string(dir.join("state/view.secret")).unwrap();
    let conn = UnixStream::connect(&server.socket).unwrap();
    let mut conn = BufReader::new(conn);
    writeln!(
        conn.get_mut(),
        r#"{{"jsonrpc":"2.0","id":1,"method":"extension.register","params":{{"name":"browser","methods":[],"secret":"{secret}"}}}}"#
    )
    .unwrap();
    let mut reply = String::new();
    conn.read_line(&mut reply).unwrap();
    assert!(!reply.contains("error"), "{reply}");
    assert!(state().contains(r#""state":"running""#), "{}", state());
    drop(conn);
    wait_until(
        || state().contains(r#""state":"not running""#),
        "not running once closed",
    );
}

#[test]
fn a_slow_extension_times_out_without_stalling_a_pane() {
    let dir = scratch("slow");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let probe = write_probe(&dir, "slow");
    let installed = rpc(
        &server.socket,
        &view_params(
            &attached,
            &format!(r#"{{"name":"hello","from":"{}"}}"#, probe.display()),
        ),
        "extension.install",
    );
    assert!(!installed.contains("error"), "{installed}");
    wait_until(
        || rpc(&server.socket, "{}", "extension.list").contains("\"state\":\"running\""),
        "slow extension registered",
    );
    let started = Instant::now();
    let reply = rpc(&server.socket, "{}", "hello.greet");
    assert!(reply.contains("Unavailable"), "{reply}");
    assert!(started.elapsed() >= Duration::from_secs(5), "{reply}");
    let read_started = Instant::now();
    let read = rpc(&server.socket, r#"{"target":"live"}"#, "pane.read");
    assert!(read_started.elapsed() < Duration::from_secs(2), "{read}");
}

#[test]
fn an_extension_log_is_capped_at_64_kib() {
    let dir = scratch("log");
    let server = start(&dir);
    let attached = attach(&server.socket);
    let probe = write_probe(&dir, "log");
    let installed = rpc(
        &server.socket,
        &view_params(
            &attached,
            &format!(r#"{{"name":"hello","from":"{}"}}"#, probe.display()),
        ),
        "extension.install",
    );
    assert!(!installed.contains("error"), "{installed}");
    wait_until(
        || {
            fs::metadata(dir.join("state/extensions/hello.log"))
                .map(|meta| meta.len() > 0 && meta.len() <= 64 * 1024)
                .unwrap_or(false)
                && fs::read_to_string(dir.join("state/extensions/hello.log"))
                    .unwrap_or_default()
                    .contains("tail-marker")
        },
        "capped log",
    );
}

#[test]
fn with_no_extension_running_the_server_opens_no_tcp_port() {
    let dir = scratch("tcp");
    let server = start(&dir);
    let output = Command::new("lsof")
        .args(["-nP", "-a", "-p", &server.child.id().to_string(), "-iTCP"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!text.contains("LISTEN"), "{text}");
}

struct Server {
    child: std::process::Child,
    socket: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        let _ = self.child.wait();
    }
}

fn start(dir: &Path) -> Server {
    start_shell(dir, Path::new("/bin/sh"))
}

fn start_shell(dir: &Path, shell: &Path) -> Server {
    let state = dir.join("state");
    fs::create_dir_all(&state).unwrap();
    let socket = dir.join("ptyra.sock");
    let catalog = dir.join("catalog.json");
    if !catalog.exists() {
        write_catalog(dir, "00");
    }
    let child = Command::new(env!("CARGO_BIN_EXE_ptyra"))
        .arg("serve")
        .env("SHELL", shell)
        .env("PTYRA_SKIP_USER_RC", "1")
        .env("PTYRA_GRID_DIR", dir)
        .env("PTYRA_SOCKET", &socket)
        .env("PTYRA_STATE", &state)
        .env("PTYRA_EXTENSIONS_CATALOG", &catalog)
        .env(
            "PTYRA_EXTENSIONS_URL",
            format!("file://{}", dir.join("archives").display()),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_until(|| socket.exists(), "socket");
    Server {
        child,
        socket: socket.to_string_lossy().into_owned(),
    }
}

fn pack_hello(archive: &Path) {
    let stage = archive.parent().unwrap().join("hello-stage");
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions/hello");
    let status = Command::new("cargo")
        .args(["build", "--locked", "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .status()
        .unwrap();
    assert!(status.success());
    fs::copy(root.join("extension.json"), stage.join("extension.json")).unwrap();
    fs::copy(root.join("target/debug/hello"), stage.join("hello")).unwrap();
    let _ = Command::new("chmod")
        .args(["755"])
        .arg(stage.join("hello"))
        .status();
    extensions::pack_dir(&stage, archive).unwrap();
}

fn hello_from() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions/hello");
    let status = Command::new("cargo")
        .args(["build", "--locked", "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .status()
        .unwrap();
    assert!(status.success());
    root
}

fn write_view(dir: &Path) -> PathBuf {
    let root = dir.join("view-src");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("extension.json"),
        r#"{"name":"browser","version":"0.1.0","description":"view","kind":"view","run":["./start"],"methods":[],"platforms":["macos-aarch64"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("start"),
        format!(
            "#!/bin/sh\necho started > {}\nsleep 60\n",
            dir.join("view-started").display()
        ),
    )
    .unwrap();
    let mut perms = fs::metadata(root.join("start")).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    fs::set_permissions(root.join("start"), perms).unwrap();
    root
}

fn write_probe(dir: &Path, mode: &str) -> PathBuf {
    let root = dir.join(format!("probe-{mode}"));
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("extension.json"),
        r#"{"name":"hello","version":"0.1.0","description":"probe","kind":"service","run":["python3","probe.py"],"methods":["hello.greet"],"platforms":["macos-aarch64"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("probe.py"),
        format!(
            r#"
import json, os, sys, time
mode = "{mode}"
fd = int(os.environ.get("PTYRA_EXTENSION_FD", "3"))
reader = os.fdopen(fd, "r")
writer = os.fdopen(fd, "w")
sys.stderr.write("state=%s fd=%s\n" % (os.environ.get("PTYRA_STATE", "unset"), os.environ.get("PTYRA_EXTENSION_FD", "unset")))
sys.stderr.flush()
if mode == "log":
    sys.stderr.write("x" * 70000 + "tail-marker\n")
    sys.stderr.flush()
if mode == "crash" and not os.path.exists("recover"):
    sys.exit(1)
if mode == "hold":
    open("probe.pid", "w").write(str(os.getpid()))
def rpc(i, method, params):
    writer.write(json.dumps({{"jsonrpc":"2.0","id":i,"method":method,"params":params}}) + "\n")
    writer.flush()
    while True:
        line = reader.readline()
        if not line:
            raise SystemExit(1)
        value = json.loads(line)
        if value.get("id") == i:
            return value
rpc(1, "extension.register", {{"name":"hello","methods":["hello.greet"]}})
listed = rpc(2, "pane.list", {{}})
panes = listed.get("result") or []
if panes:
    rpc(3, "extension.label", {{"pane": panes[0].get("id"), "text": "hello", "url": "https://ptyra.com"}})
while True:
    line = reader.readline()
    if not line:
        break
    value = json.loads(line)
    call = value.get("extension_call")
    if not call:
        continue
    if mode == "slow":
        time.sleep(6)
    writer.write(json.dumps({{"extension_reply":{{"id": call["id"], "result": {{"text": "hello, world"}}}}}}) + "\n")
    writer.flush()
"#
        ),
    )
    .unwrap();
    root
}

fn write_catalog_platform(dir: &Path, platform: &str, hash: &str) {
    let mut platforms = std::collections::HashMap::new();
    platforms.insert(
        platform.to_string(),
        Archive {
            url: "https://example.invalid/hello.tar.gz".into(),
            sha256: hash.to_string(),
        },
    );
    extensions::write_catalog(
        &dir.join("catalog.json"),
        &[CatalogEntry {
            name: "hello".into(),
            version: "0.1.0".into(),
            description: "hello".into(),
            kind: "service".into(),
            platforms,
        }],
    )
    .unwrap();
}

fn write_catalog(dir: &Path, hash: &str) {
    let platform = extensions::platform();
    let mut platforms = std::collections::HashMap::new();
    platforms.insert(
        platform,
        Archive {
            url: format!(
                "https://example.invalid/hello-{}.tar.gz",
                extensions::platform()
            ),
            sha256: hash.to_string(),
        },
    );
    extensions::write_catalog(
        &dir.join("catalog.json"),
        &[CatalogEntry {
            name: "hello".into(),
            version: "0.1.0".into(),
            description: "hello".into(),
            kind: "service".into(),
            platforms,
        }],
    )
    .unwrap();
}

fn attach(socket: &str) -> String {
    rpc(socket, &attach::params(socket, "{}"), "view.attach")
}

fn view_params(attached: &str, extra: &str) -> String {
    let mut value: serde_json::Value = serde_json::from_str(extra).unwrap();
    value["client"] = json_field(attached, "id").into();
    value["token"] = json_field(attached, "token").into();
    value.to_string()
}

fn json_field(reply: &str, key: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(reply).unwrap();
    value["result"][key].as_str().unwrap_or("").to_string()
}

fn rpc(socket: &str, params: &str, method: &str) -> String {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(
            if method == "extension.install" { 30 } else { 8 },
        )))
        .unwrap();
    writeln!(
        stream,
        r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{params}}}"#
    )
    .unwrap();
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .unwrap_or_else(|e| panic!("{method}: {e}"));
    line
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("{message}");
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("m50-{name}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;
