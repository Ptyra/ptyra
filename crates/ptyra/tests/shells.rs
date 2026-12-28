//! M34: shell integration parity. Each shell found on the machine runs through a
//! real server. An absent shell is skipped with a printed reason.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ptyra::frame::{decode_all, ServerFrame};
use serde_json::{json as value, Value};

const SHELLS: [&str; 5] = ["/bin/bash", "/bin/zsh", "fish", "nu", "elvish"];

/// Every integrated shell reports the block, its exit code, its cwd from OSC 7, and
/// a command line whose nonce matches, and a program it runs cannot see the nonce.
#[test]
fn every_shell_reports_blocks_cwd_and_a_verified_command() {
    for name in SHELLS {
        let Some(shell) = find(name) else {
            eprintln!("skip {name}: not installed");
            continue;
        };
        let server = Server::start(&format!("report-{}", base(name)), &shell, &[]);
        let run = server.run("echo m34;echo two");
        let block = &run["block"];
        assert_eq!(block["exit_code"], 0, "{name}: {run}");
        assert_eq!(
            block["command_reported"], "echo m34;echo two",
            "{name}: {run}"
        );
        assert_eq!(block["report_verified"], true, "{name}: {run}");
        assert!(
            block["cwd"].as_str().is_some_and(|cwd| !cwd.is_empty()),
            "{name}: {run}"
        );
        // /usr/bin/printenv exits 1 when the variable is not set.
        let hidden = server.run("/usr/bin/printenv PTYRA_NONCE");
        assert_eq!(hidden["block"]["exit_code"], 1, "{name}: {hidden}");
        // A name every remote host has. nu and elvish spell $TERM differently, so sh reads it.
        let term = server.run("/bin/sh -c 'test $TERM = xterm-256color'");
        assert_eq!(term["block"]["exit_code"], 0, "{name}: {term}");
    }
}

/// `claude` runs the user's own program with ptyra's settings, then the user's arguments (M57).
#[test]
fn claude_is_connected_in_every_shell() {
    let dir = scratch("claude-bin");
    fs::create_dir_all(&dir).unwrap();
    let program = dir.join("claude");
    fs::write(
        &program,
        "#!/bin/sh\nfor a; do printf '%s\\0' \"$a\"; done > \"$CLAUDE_ARGS\"\n",
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    let out = dir.join("args");
    let out = out.to_str().unwrap();
    let ran_after = |before: &str, name: &str, shell: &Path, env: &[(&str, &str)]| -> Vec<String> {
        let _ = fs::remove_file(out);
        let mut all = vec![("PATH", path.as_str()), ("CLAUDE_ARGS", out)];
        all.extend_from_slice(env);
        let server = Server::start(&format!("claude-{name}"), shell, &all);
        let run = server.run(&format!("{before}claude mcp 'two words' --x=1"));
        assert_eq!(run["block"]["exit_code"], 0, "{name}: {run}");
        let text = fs::read_to_string(out).unwrap_or_else(|e| panic!("{name}: {e} {run}"));
        text.split_terminator('\0').map(str::to_owned).collect()
    };
    let ran = |name: &str, shell: &Path, env: &[(&str, &str)]| ran_after("", name, shell, env);
    let typed = ["mcp", "two words", "--x=1"];
    for name in SHELLS {
        let Some(shell) = find(name) else {
            eprintln!("skip {name}: not installed");
            continue;
        };
        let args = ran(base(name), &shell, &[("CLAUDECODE", "")]);
        assert_eq!(args[0], "--settings", "{name}: {args:?}");
        let settings: Value = serde_json::from_str(&args[1]).unwrap();
        assert_eq!(settings, ptyra::report::claude_settings(), "{name}");
        assert_eq!(args[2..], typed, "{name}");
    }
    for (name, rc) in [("zsh", ".zshrc"), ("bash", ".bashrc")] {
        let shell = PathBuf::from(format!("/bin/{name}"));
        // Claude Code's own shell: a nested run must not report over the outer one.
        let nested = "export CLAUDECODE=1; ";
        let args = ran_after(nested, &format!("nested-{name}"), &shell, &[]);
        assert_eq!(args, typed, "{name}");
        // A server that was itself started from Claude Code still gives its panes a clean start.
        let session = [("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", "outer")];
        let clean = "test -z \"$CLAUDE_CODE_SESSION_ID$CLAUDECODE\" && ";
        let args = ran_after(clean, &format!("inherited-{name}"), &shell, &session);
        assert_eq!(args[0], "--settings", "{name}: {args:?}");
        // An alias still reaches ptyra's function, and the user's own function wins.
        let home = dir.join(name);
        fs::create_dir_all(&home).unwrap();
        let mine = [
            ("HOME", home.to_str().unwrap()),
            ("PTYRA_SKIP_USER_RC", ""),
            ("CLAUDECODE", ""),
        ];
        fs::write(home.join(rc), "alias claude='claude --mine'\n").unwrap();
        let args = ran(&format!("alias-{name}"), &shell, &mine);
        assert_eq!(args[0], "--settings", "{name}: {args:?}");
        assert_eq!(args[2..], ["--mine", "mcp", "two words", "--x=1"], "{name}");
        fs::write(home.join(rc), "claude() { command claude own \"$@\"; }\n").unwrap();
        let args = ran(&format!("own-{name}"), &shell, &mine);
        assert_eq!(args, ["own", "mcp", "two words", "--x=1"], "{name}");
    }
}

/// `codex` gets ptyra's hooks for one run the same way (M57).
#[test]
fn codex_is_connected_in_every_shell() {
    let dir = scratch("codex-bin");
    fs::create_dir_all(&dir).unwrap();
    let program = dir.join("codex");
    fs::write(
        &program,
        "#!/bin/sh\nfor a; do printf '%s\\0' \"$a\"; done > \"$CODEX_ARGS\"\n",
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    let out = dir.join("args");
    let out = out.to_str().unwrap();
    for name in SHELLS {
        let Some(shell) = find(name) else {
            eprintln!("skip {name}: not installed");
            continue;
        };
        // The server itself may have been started from inside Codex.
        let env = [
            ("PATH", path.as_str()),
            ("CODEX_ARGS", out),
            ("CODEX_THREAD_ID", "outer"),
        ];
        let server = Server::start(&format!("codex-{}", base(name)), &shell, &env);
        let ran = |line: &str| -> Vec<String> {
            let _ = fs::remove_file(out);
            let run = server.run(line);
            assert_eq!(run["block"]["exit_code"], 0, "{name}: {run}");
            let text = fs::read_to_string(out).unwrap_or_else(|e| panic!("{name}: {e} {run}"));
            text.split_terminator('\0').map(str::to_owned).collect()
        };
        let config = ptyra::report::codex_config();
        let args = ran("codex resume 'two words' --x=1");
        assert_eq!(
            args,
            ["-c", &config, "resume", "two words", "--x=1"],
            "{name}"
        );
        // Codex's own shell: a nested run must not report over the outer one.
        if matches!(base(name), "zsh" | "bash") {
            let args = ran("export CODEX_THREAD_ID=1; codex exec");
            assert_eq!(args, ["exec"], "{name}");
        }
    }
}

/// bash 3.2 reports the command line through its DEBUG trap, not a bash 4 feature.
#[test]
fn macos_bash_3_2_is_integrated() {
    let version = Command::new("/bin/bash").arg("--version").output().unwrap();
    let text = String::from_utf8_lossy(&version.stdout);
    if !text.contains("version 3.2") {
        eprintln!(
            "skip: /bin/bash is not 3.2: {}",
            text.lines().next().unwrap_or("")
        );
        return;
    }
    let server = Server::start("bash32", Path::new("/bin/bash"), &[]);
    let run = server.run("false");
    assert_eq!(run["block"]["exit_code"], 1, "{run}");
    assert_eq!(run["block"]["command_reported"], "false", "{run}");
    assert_eq!(run["block"]["state"], "finished", "{run}");
}

/// A click on the prompt row moves the cursor there. While a command runs, it does not.
#[test]
fn click_to_move_works_only_at_the_prompt() {
    let server = Server::start("click", Path::new("/bin/zsh"), &[]);
    let attached = server.rpc("view.attach", "{}");
    let reply = json(&attached);
    let me = reply["result"]["id"].as_str().unwrap();
    server.run("PS1='test> '");
    // Typed text waits in the server's prompt editor. A right arrow, a no-op at the
    // end of the line, hands it to the shell, as any non-editable key does.
    server.rpc(
        "view.input",
        &view::params(&attached, r#"{"keys":"echo abcdef"}"#),
    );
    server.rpc(
        "view.input",
        &view::params(&attached, r#"{"keys":"\u001b[C"}"#),
    );
    let (row, col) = server.find_text(me, "echo abcdef");
    // Click on the `a`, then type there.
    let click = server.rpc(
        "view.click",
        &view::params(
            &attached,
            &format!(r#"{{"client":"{me}","row":{row},"col":{}}}"#, col + 5),
        ),
    );
    assert!(click.contains(r#""moved":6"#), "{click}");
    server.rpc("view.input", &view::params(&attached, r#"{"keys":"X\r"}"#));
    server.find_text(me, "Xabcdef");

    // A running program: the click writes nothing.
    server.rpc(
        "view.input",
        &view::params(&attached, r#"{"keys":"sleep 3\r"}"#),
    );
    thread::sleep(Duration::from_millis(800));
    let click = server.rpc(
        "view.click",
        &view::params(
            &attached,
            &format!(r#"{{"client":"{me}","row":{row},"col":0}}"#),
        ),
    );
    assert!(click.contains(r#""moved":0"#), "{click}");
}

/// The wheel scrolls the page of a full-screen program, by arrow keys in `less` and by
/// mouse reports in `vim`. At the prompt it writes nothing.
#[test]
fn the_wheel_scrolls_full_screen_programs() {
    let server = Server::start("wheel", Path::new("/bin/zsh"), &[]);
    let attached = server.rpc("view.attach", "{}");
    let me = json(&attached)["result"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let wheel = |lines: i32| {
        let turn = format!(r#"{{"client":"{me}","row":2,"col":3,"lines":{lines}}}"#);
        json(&server.rpc("view.wheel", &view::params(&attached, &turn)))
    };
    let keys = |keys: &str| {
        let keys = value!({ "keys": keys }).to_string();
        server.rpc("view.input", &view::params(&attached, &keys));
    };
    let file = temp::dir().join("wheel.txt");
    fs::write(
        &file,
        (1001..1301).map(|n| format!("{n}\n")).collect::<String>(),
    )
    .unwrap();
    let file = file.display();
    assert_eq!(wheel(3)["result"]["wrote"], 0);
    // Small steps, as a hand makes them: with the older mouse format, which vim picks on
    // some systems, it takes a burst of equal reports as one.
    let turn_to = |lines: i32, needle: &str, program: &str| {
        wait_until(
            || {
                wheel(lines);
                let frame = json(&server.rpc("view.frame", &format!(r#"{{"client":"{me}"}}"#)));
                frame["result"]["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(needle))
            },
            &format!("{needle} in {program}"),
            10,
        );
    };
    for (program, quit) in [
        (format!("less {file}"), "q"),
        (format!("vim -u NONE -N -c 'set mouse=a' {file}"), ":q!\r"),
    ] {
        if find(program.split(' ').next().unwrap()).is_none() {
            eprintln!("skip {program}: not installed");
            continue;
        }
        keys(&format!("{program}\r"));
        server.find_text(&me, "1010");
        turn_to(2, "1045", &program);
        turn_to(-2, "1001", &program);
        keys(quit);
        wait_until(|| wheel(1)["result"]["wrote"] == 0, "the prompt", 10);
    }
    // Without the view's token nothing is written.
    let bare = server.rpc(
        "view.wheel",
        &format!(r#"{{"client":"{me}","row":0,"col":0,"lines":1}}"#),
    );
    assert!(bare.contains("Rejected"), "{bare}");
}

/// A click in `vim` moves its cursor there and a drag selects. At the prompt neither writes.
#[test]
fn the_mouse_reaches_a_program_that_took_it() {
    if find("vim").is_none() {
        eprintln!("skip: vim is not installed");
        return;
    }
    let server = Server::start("mouse", Path::new("/bin/zsh"), &[]);
    let attached = server.rpc("view.attach", "{}");
    let me = json(&attached)["result"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mouse = |action: &str, row: u16, col: u16| {
        let event = value!({"row": row, "col": col, "action": action, "button": "left"});
        json(&server.rpc("view.mouse", &view::params(&attached, &event.to_string())))
    };
    let keys = |keys: &str| {
        let keys = value!({ "keys": keys }).to_string();
        server.rpc("view.input", &view::params(&attached, &keys));
    };
    let frame = || json(&server.rpc("view.frame", &format!(r#"{{"client":"{me}"}}"#)));
    let file = temp::dir().join("mouse.txt");
    fs::write(&file, "alpha\nbravo\ncharlie\n").unwrap();
    assert_eq!(mouse("press", 1, 2)["result"]["wrote"], 0);
    assert!(mouse("tap", 1, 2).to_string().contains("Rejected"));
    let set = "set mouse=a ttymouse=sgr";
    keys(&format!("vim -u NONE -N -c '{set}' {}\r", file.display()));
    server.find_text(&me, "charlie");
    wait_until(|| frame()["result"]["mouse"] == true, "vim's mouse", 10);
    mouse("press", 1, 2);
    mouse("release", 1, 2);
    keys("iX\u{1b}");
    server.find_text(&me, "brXavo");
    mouse("press", 2, 0);
    mouse("move", 2, 3);
    mouse("release", 2, 3);
    keys("d");
    keys(":wq\r");
    // vim also turns the mouse off while it runs a command, so the file says when it is done.
    wait_until(
        || fs::read_to_string(&file).is_ok_and(|text| text == "alpha\nbrXavo\nlie\n"),
        "the edited file",
        10,
    );
    wait_until(
        || mouse("release", 1, 2)["result"]["wrote"] == 0,
        "the prompt",
        10,
    );
}

/// Keys typed right after Enter, before the shell starts the command, are
/// type-ahead for that command, as in any terminal. They used to sit in the
/// prompt editor and vanish when the command started.
#[test]
fn keys_typed_right_after_enter_reach_the_command() {
    // One call: the server handles `abc` before the shell can report 133;C.
    let server = Server::start("typeahead", Path::new("/bin/zsh"), &[]);
    let attached = server.rpc("view.attach", "{}");
    let me = json(&attached)["result"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    server.run("true");
    server.rpc(
        "view.input",
        &view::params(&attached, r#"{"keys":"read v; echo got:$v\rabc"}"#),
    );
    thread::sleep(Duration::from_millis(500));
    server.rpc("view.input", &view::params(&attached, r#"{"keys":"\r"}"#));
    server.find_text(&me, "got:abc");
}

/// A jump moves only that client's scroll, by block, and writes nothing.
#[test]
fn prompt_jumps_move_one_clients_scroll_by_block() {
    let server = Server::start("jump", Path::new("/bin/zsh"), &[]);
    let me = server.attach("{}");
    let other = server.attach("{}");
    for word in ["one", "two", "three"] {
        server.run(&format!("echo {word}"));
    }
    let first = server.rpc(
        "view.jump",
        &format!(r#"{{"client":"{me}","to":"previous"}}"#),
    );
    let second = server.rpc(
        "view.jump",
        &format!(r#"{{"client":"{me}","to":"previous"}}"#),
    );
    let (first, second) = (scroll_of(&first), scroll_of(&second));
    assert!(first > 0 && second < first, "{first} then {second}");
    let back = server.rpc("view.jump", &format!(r#"{{"client":"{me}","to":"next"}}"#));
    assert_eq!(scroll_of(&back), first);
    let frame = server.rpc("view.frame", &format!(r#"{{"client":"{other}"}}"#));
    assert!(frame.contains(r#""scroll":0"#), "{frame}");
}

/// A split or a new pane without `cwd` starts where the source pane's shell is.
#[test]
fn new_panes_start_in_the_source_panes_directory() {
    let dir = fs::canonicalize(temp::dir())
        .unwrap()
        .join(format!("m34-cwd-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let server = Server::start("cwd", Path::new("/bin/zsh"), &[]);
    server.run(&format!("cd {}", dir.display()));
    let split = server.rpc("pane.split", r#"{"direction":"right"}"#);
    let created = server.rpc("pane.create", "{}");
    for reply in [split, created] {
        let pane = json(&reply)["result"]["id"]
            .as_str()
            .expect("pane id")
            .to_string();
        let run = server.run_on(&pane, "pwd");
        assert_eq!(run["block"]["cwd"], dir.display().to_string(), "{run}");
    }
}

/// A resize at the prompt reaches the PTY and the emulator, leaves one prompt, and
/// mints no block. Only the size owner resizes. bash with a two-line prompt is the
/// hard case: it redraws only the last line, so the emulator clears the rest.
#[test]
fn a_resize_at_the_prompt_leaves_one_prompt() {
    // Ubuntu's system bashrc replaces inherited PS1 before the interactive rc file.
    let home = scratch("bash-resize");
    fs::write(home.join(".bashrc"), r"PS1='m34-top-line\n\$ '").unwrap();
    for (shell, env) in [
        ("/bin/zsh", vec![]),
        (
            "/bin/bash",
            vec![("HOME", home.to_str().unwrap()), ("PTYRA_SKIP_USER_RC", "")],
        ),
    ] {
        let server = Server::start(&format!("resize-{}", base(shell)), Path::new(shell), &env);
        let mut owner = server.grid();
        let mut other = server.grid();
        server.run(if shell.ends_with("zsh") {
            "PS1='test> '"
        } else {
            "true"
        });
        let before = server.blocks();
        // The command is finished before the next prompt is drawn. Text typed in between is echoed twice.
        let prompt = if shell.ends_with("zsh") { "test>" } else { "$" };
        wait_until(
            || {
                let rows = last_screen(&mut server.grid());
                let last = rows.iter().rfind(|row| !row.0.trim().is_empty());
                last.is_some_and(|row| row.0.trim() == prompt)
            },
            "prompt",
            20,
        );
        // Typed text waits in the server's editor; a right arrow hands it to the shell.
        let attached = server.rpc("view.attach", "{}");
        server.rpc(
            "view.input",
            &view::params(&attached, r#"{"keys":"echo resize-marker-0123456789"}"#),
        );
        server.rpc(
            "view.input",
            &view::params(&attached, r#"{"keys":"\u001b[C"}"#),
        );
        thread::sleep(Duration::from_millis(500));
        send(&mut other, r#"{"resize":{"rows":20,"cols":33}}"#);
        thread::sleep(Duration::from_millis(500));
        assert_ne!(
            last_width(&mut owner),
            33,
            "{shell}: a client that is not the owner resized"
        );
        // bash redraws only the cursor's row, so its input must not wrap at either width:
        // a wrapped bash line leaves its upper rows behind, in Ghostty too.
        let widths: &[u16] = if shell.ends_with("bash") {
            &[60, 90, 45, 90]
        } else {
            &[20, 90, 15, 90]
        };
        for cols in widths {
            send(
                &mut owner,
                &format!(r#"{{"resize":{{"rows":20,"cols":{cols}}}}}"#),
            );
            thread::sleep(Duration::from_millis(400));
        }
        let rows = last_screen(&mut owner);
        assert_eq!(rows.first().map_or(0, |row| row.1), 90, "{shell}: {rows:?}");
        let text: Vec<&str> = rows
            .iter()
            .map(|row| row.0.trim_end())
            .filter(|row| !row.is_empty())
            .collect();
        let count = |needle: &str| text.iter().filter(|row| row.contains(needle)).count();
        assert_eq!(count("resize-marker"), 1, "{shell}: {text:#?}");
        if shell.ends_with("bash") {
            assert_eq!(
                count("m34-top-line"),
                2,
                "{shell}: one for `true`, one now: {text:#?}"
            );
        }
        assert_eq!(server.blocks(), before, "{shell}: no block was minted");
    }
}

#[test]
fn resizing_a_multiline_zsh_prompt_clears_the_old_first_line() {
    let server = Server::start("resize-multiline", Path::new("/bin/zsh"), &[]);
    let mut owner = server.grid();
    server.run(r#"setopt promptsubst; theme() { PS1='TOP-${COLUMNS}${(l:$((COLUMNS-12))::.:)}'$'\nREADY '; RPROMPT='RIGHT' }; precmd_functions+=(theme); printf '\033[2J\033[H'"#);
    let before = server.blocks();
    let old = last_screen(&mut owner);
    assert!(old.iter().any(|row| row.0.starts_with("TOP-")), "{old:?}");
    send(&mut owner, r#"{"resize":{"rows":20,"cols":40}}"#);
    let rows = last_screen(&mut owner);
    assert!(
        rows.iter().any(|row| row.0.starts_with("TOP-40")),
        "{rows:?}"
    );
    assert_eq!(
        rows.iter().filter(|row| row.0.starts_with("TOP-")).count(),
        1,
        "{rows:?}"
    );
    assert_eq!(server.blocks(), before);
}

/// A precmd added after the hooks (as powerlevel10k does) may replace PS1.
/// The next prompt still carries the marks, so the editor takes another line.
#[test]
fn a_late_prompt_hook_keeps_the_editor_open() {
    let Some(shell) = find("/bin/zsh") else {
        eprintln!("skip /bin/zsh: not installed");
        return;
    };
    let home = scratch("late-ps1");
    fs::write(
        home.join(".zshrc"),
        "_late_init() { precmd_functions+=(_late_prompt) }\n\
         _late_prompt() { PS1='READY %# ' }\n\
         precmd_functions+=(_late_init)\n",
    )
    .unwrap();
    let home = home.display().to_string();
    let server = Server::start(
        "late-ps1",
        &shell,
        &[("PTYRA_SKIP_USER_RC", ""), ("HOME", home.as_str())],
    );
    server.run("true");
    let mut status = String::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        status = json(&server.rpc("view.frame", "{}"))["result"]["status"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if status.starts_with("edit") {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(
        status.starts_with("edit"),
        "the prompt after a replaced PS1 did not open the editor: {status}"
    );
    let attached = server.rpc("view.attach", "{}");
    let typed = server.rpc("view.input", &view::params(&attached, r#"{"keys":"z"}"#));
    assert!(typed.contains("\"wrote\":0"), "{typed}");
    let status = json(&server.rpc("view.frame", "{}"))["result"]["status"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(status.contains('z'), "{status}");
}

/// `PTYRA_SUDO=1` wraps sudo to keep TERM. Without it, sudo is the plain command.
#[test]
fn the_sudo_wrapper_is_opt_in() {
    let bin = scratch("fake-sudo");
    let log = bin.join("args");
    fs::write(
        bin.join("sudo"),
        format!("#!/bin/sh\necho \"$@\" > {}\n", log.display()),
    )
    .unwrap();
    Command::new("chmod")
        .arg("+x")
        .arg(bin.join("sudo"))
        .status()
        .unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    for (opt_in, name) in [
        (true, "/bin/zsh"),
        (true, "/bin/bash"),
        (true, "fish"),
        (false, "/bin/zsh"),
    ] {
        let Some(shell) = find(name) else {
            eprintln!("skip {name}: not installed");
            continue;
        };
        let _ = fs::remove_file(&log);
        let mut env = vec![("PATH", path.as_str())];
        if opt_in {
            env.push(("PTYRA_SUDO", "1"));
        }
        let server = Server::start(&format!("sudo-{}-{opt_in}", base(name)), &shell, &env);
        server.run("sudo id");
        let args = fs::read_to_string(&log).unwrap_or_default();
        assert_eq!(
            args.contains("--preserve-env=TERM"),
            opt_in,
            "{name}: {args}"
        );
        assert!(args.trim_end().ends_with("id"), "{name}: {args}");
    }
}

fn save_prompt(server: &Server, style: &str, items: &[&str]) {
    let attached = server.rpc("view.attach", "{}");
    let look = value!({
        "colors": null,
        "prompt": {"style": style, "items": items}
    });
    let reply = server.rpc(
        "look.set",
        &view::params(&attached, &value!({"look": look}).to_string()),
    );
    assert!(reply.contains("\"result\""), "{reply}");
}

fn open_pane(server: &Server, cwd: Option<&Path>) -> String {
    let params = match cwd {
        Some(cwd) => value!({"cwd": cwd, "focus": true}),
        None => value!({"focus": true}),
    };
    let created = json(&server.rpc("pane.create", &params.to_string()));
    created["result"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{created}"))
        .to_string()
}

fn frame_text(server: &Server, client: &str) -> String {
    json(&server.rpc("view.frame", &format!(r#"{{"client":"{client}"}}"#)))["result"]["text"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

fn show_pane(server: &Server, pane: &str) -> String {
    let attached = server.rpc("view.attach", "{}");
    let client = json(&attached)["result"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let shown = server.rpc(
        "view.show",
        &view::params(&attached, &value!({"pane": pane}).to_string()),
    );
    assert!(shown.contains("\"result\""), "{shown}");
    client
}

fn wait_prompt(server: &Server, client: &str, needle: &str) -> String {
    let mut text = String::new();
    wait_until(
        || {
            text = frame_text(server, client);
            text.contains(needle)
        },
        &format!("{needle} in prompt"),
        15,
    );
    text
}

/// Both prompt styles draw, blocks still report, and children cannot see `PTYRA_PROMPT`.
#[test]
fn a_prompt_style_draws_and_keeps_blocks() {
    let Some(shell) = find("/bin/zsh") else {
        eprintln!("skip zsh: not installed");
        return;
    };
    for style in ["simple", "two-line"] {
        let server = Server::start(&format!("prompt-{style}"), &shell, &[]);
        save_prompt(&server, style, &["path", "branch", "duration"]);
        let pane = open_pane(&server, None);
        let client = show_pane(&server, &pane);
        let text = wait_prompt(&server, &client, "❯");
        assert!(text.contains('❯'), "{style}: {text}");
        let run = server.run_on(&pane, "echo m63; false");
        assert_eq!(run["block"]["exit_code"], 1, "{style}: {run}");
        assert_eq!(
            run["block"]["command_reported"], "echo m63; false",
            "{style}: {run}"
        );
        let hidden = server.run_on(&pane, "/usr/bin/printenv PTYRA_PROMPT");
        assert_eq!(hidden["block"]["exit_code"], 1, "{style}: {hidden}");
        let timed = server.run_on(&pane, "sleep 3");
        assert_eq!(timed["block"]["exit_code"], 0, "{style}: {timed}");
        let mut after = String::new();
        wait_until(
            || {
                after = frame_text(&server, &client);
                duration_seconds(&after).is_some_and(|secs| secs >= 3)
            },
            &format!("{style}: duration in prompt"),
            15,
        );
        assert!(
            duration_seconds(&after).is_some_and(|secs| secs >= 3),
            "{style}: {after}"
        );
        // Enter on an empty line ran nothing, so the next prompt shows no duration.
        thread::sleep(Duration::from_secs(3));
        let attached = server.rpc("view.attach", "{}");
        server.rpc(
            "view.show",
            &view::params(&attached, &value!({"pane": pane}).to_string()),
        );
        let arrows = after.matches('❯').count();
        server.rpc("view.input", &view::params(&attached, r#"{"keys":"\r"}"#));
        wait_until(
            || {
                after = frame_text(&server, &client);
                after.matches('❯').count() > arrows
            },
            &format!("{style}: a prompt after Enter"),
            15,
        );
        let durations = after
            .split_whitespace()
            .filter(|word| duration_seconds(word).is_some())
            .count();
        assert_eq!(durations, 1, "{style}: {after}");
    }
}

/// Click-to-move still works at a drawn prompt.
#[test]
fn a_prompt_style_keeps_click_to_move() {
    let server = Server::start("prompt-click", Path::new("/bin/zsh"), &[]);
    save_prompt(&server, "two-line", &["path"]);
    let pane = open_pane(&server, None);
    let attached = server.rpc("view.attach", "{}");
    let me = json(&attached)["result"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    server.rpc(
        "view.show",
        &view::params(&attached, &value!({"pane": pane}).to_string()),
    );
    wait_prompt(&server, &me, "❯");
    for keys in ["echo abcdef", "\u{1b}[C"] {
        server.rpc(
            "view.input",
            &view::params(&attached, &value!({"keys": keys}).to_string()),
        );
    }
    let (row, col) = server.find_text(&me, "echo abcdef");
    let click = server.rpc(
        "view.click",
        &view::params(
            &attached,
            &value!({"client": me, "row": row, "col": col + 5}).to_string(),
        ),
    );
    assert!(click.contains(r#""moved":6"#), "{click}");
    server.rpc("view.input", &view::params(&attached, r#"{"keys":"X\r"}"#));
    server.find_text(&me, "Xabcdef");
}

/// A prompt style replaces Powerlevel10k and a theme that resets PROMPT every time.
#[test]
fn a_prompt_style_replaces_a_theme() {
    let Some(shell) = find("/bin/zsh") else {
        eprintln!("skip zsh: not installed");
        return;
    };
    let home = scratch("theme-home");
    fs::write(
        home.join(".zshrc"),
        r#"
prompt_powerlevel9k_teardown() { PROMPT='torn-down '; RPROMPT=; }
precmd() { PROMPT='THEME> '; RPROMPT='RIGHT'; }
"#,
    )
    .unwrap();
    let server = Server::start(
        "replace-theme",
        &shell,
        &[("HOME", home.to_str().unwrap()), ("PTYRA_SKIP_USER_RC", "")],
    );
    save_prompt(&server, "simple", &["path"]);
    let pane = open_pane(&server, None);
    let client = show_pane(&server, &pane);
    let text = wait_prompt(&server, &client, "❯");
    assert!(text.contains('❯'), "{text}");
    assert!(!text.contains("THEME>"), "{text}");
    assert!(!text.contains("RIGHT"), "{text}");
    assert!(!text.contains("torn-down"), "{text}");
}

/// Folder and branch names are shown as text, even with prompt_subst.
#[test]
fn names_in_the_prompt_never_run() {
    let Some(shell) = find("/bin/zsh") else {
        eprintln!("skip zsh: not installed");
        return;
    };
    let home = scratch("subst-home");
    fs::write(home.join(".zshrc"), "setopt prompt_subst\n").unwrap();
    let work = scratch("subst-work");
    let folder = work.join("$(touch X)`touch Y`%F{red}");
    fs::create_dir_all(&folder).unwrap();
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(&folder)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    };
    git(&["init"]);
    git(&["commit", "--allow-empty", "-m", "init"]);
    git(&["checkout", "-b", "$(touch${IFS}X)"]);
    let server = Server::start(
        "never-run",
        &shell,
        &[("HOME", home.to_str().unwrap()), ("PTYRA_SKIP_USER_RC", "")],
    );
    save_prompt(&server, "simple", &["path", "branch"]);
    let pane = open_pane(&server, Some(&folder));
    let client = show_pane(&server, &pane);
    // A long prompt wraps at a column that depends on the temporary folder's name.
    let text = wait_prompt(&server, &client, "❯").replace('\n', "");
    assert!(text.contains("$(touch${IFS}X)"), "{text}");
    assert!(text.contains("%F{red}"), "{text}");
    assert!(!folder.join("X").exists(), "folder name ran");
    assert!(!folder.join("Y").exists(), "backticks ran");
    assert!(!work.join("X").exists(), "branch name ran");
}

/// No repository, a detached HEAD, and a missing git stay quiet.
#[test]
fn no_repository_is_quiet() {
    let Some(shell) = find("/bin/zsh") else {
        eprintln!("skip zsh: not installed");
        return;
    };
    let server = Server::start("quiet-repo", &shell, &[]);
    save_prompt(&server, "simple", &["path", "branch"]);

    let plain = scratch("not-a-repo");
    let pane = open_pane(&server, Some(&plain));
    let client = show_pane(&server, &pane);
    let text = wait_prompt(&server, &client, "❯");
    assert!(!text.to_lowercase().contains("fatal"), "{text}");
    assert!(!text.contains("not a git"), "{text}");

    let repo = scratch("detached");
    let git = |args: &[&str]| {
        assert!(Command::new("git")
            .args(args)
            .current_dir(&repo)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .status()
            .unwrap()
            .success());
    };
    git(&["init"]);
    git(&["commit", "--allow-empty", "-m", "init"]);
    git(&["checkout", "--detach"]);
    let head = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "--short", "HEAD"])
            .current_dir(&repo)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let head = head.trim();
    let pane = open_pane(&server, Some(&repo));
    let client = show_pane(&server, &pane);
    let text = wait_prompt(&server, &client, head);
    assert!(text.contains(head), "{text}");

    let farm = scratch("no-git-path");
    let path = path_without_git(&farm);
    let server = Server::start("no-git", &shell, &[("PATH", path.as_str())]);
    save_prompt(&server, "simple", &["path", "branch"]);
    let pane = open_pane(&server, Some(&plain));
    let client = show_pane(&server, &pane);
    let text = wait_prompt(&server, &client, "❯");
    assert!(!text.to_lowercase().contains("fatal"), "{text}");
    assert!(!text.contains("command not found"), "{text}");
}

/// A PATH with every command except `git`, so the shell can still start.
fn path_without_git(dir: &Path) -> String {
    let mut seen = std::collections::HashSet::new();
    for src in std::env::split_paths(&std::env::var("PATH").unwrap()) {
        let Ok(entries) = fs::read_dir(&src) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == "git" || !seen.insert(name.clone()) {
                continue;
            }
            let _ = std::os::unix::fs::symlink(entry.path(), dir.join(&name));
        }
    }
    dir.to_str().unwrap().to_string()
}

/// Instant prompt stays off for this shell, and the cache file is left alone.
#[test]
fn the_old_bar_never_flashes() {
    let Some(shell) = find("/bin/zsh") else {
        eprintln!("skip zsh: not installed");
        return;
    };
    let home = scratch("flash-home");
    let cache = scratch("flash-cache");
    let user = String::from_utf8(Command::new("id").arg("-un").output().unwrap().stdout)
        .unwrap()
        .trim()
        .to_string();
    let file = cache.join(format!("p10k-instant-prompt-{user}.zsh"));
    let body = r#"
[[ $POWERLEVEL9K_INSTANT_PROMPT != 'off' ]] || return
print -r -- OLD_BAR
"#;
    fs::write(&file, body).unwrap();
    fs::write(
        home.join(".zshrc"),
        "if [[ -r \"${XDG_CACHE_HOME:-$HOME/.cache}/p10k-instant-prompt-${(%):-%n}.zsh\" ]]; then\n  source \"${XDG_CACHE_HOME:-$HOME/.cache}/p10k-instant-prompt-${(%):-%n}.zsh\"\nfi\n",
    )
    .unwrap();
    let server = Server::start(
        "no-flash",
        &shell,
        &[
            ("HOME", home.to_str().unwrap()),
            ("XDG_CACHE_HOME", cache.to_str().unwrap()),
            ("PTYRA_SKIP_USER_RC", ""),
        ],
    );
    save_prompt(&server, "two-line", &["path"]);
    let pane = open_pane(&server, None);
    let client = show_pane(&server, &pane);
    let text = wait_prompt(&server, &client, "❯");
    assert!(!text.contains("OLD_BAR"), "{text}");
    assert_eq!(fs::read_to_string(&file).unwrap(), body);
}

/// Other shells keep their own prompt.
#[test]
fn other_shells_keep_their_prompt() {
    let Some(shell) = find("/bin/bash") else {
        eprintln!("skip bash: not installed");
        return;
    };
    let server = Server::start("bash-prompt", &shell, &[]);
    save_prompt(&server, "simple", &["path", "branch", "duration"]);
    let pane = open_pane(&server, None);
    let hidden = server.run_on(&pane, "/usr/bin/printenv PTYRA_PROMPT");
    assert_eq!(hidden["block"]["exit_code"], 1, "{hidden}");
    let client = show_pane(&server, &pane);
    let text = frame_text(&server, &client);
    assert!(!text.contains('❯'), "{text}");
}

fn find(name: &str) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Path::new(name).exists().then(|| PathBuf::from(name));
    }
    let out = Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {name}"))
        .output()
        .ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn base(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m34-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| panic!("{text}"))
}

fn scroll_of(reply: &str) -> u64 {
    json(reply)["result"]["scroll"]
        .as_u64()
        .unwrap_or_else(|| panic!("{reply}"))
}

struct Server {
    child: Child,
    socket: String,
}

impl Server {
    fn start(name: &str, shell: &Path, env: &[(&str, &str)]) -> Self {
        let state = scratch(name).join("state");
        let socket = format!(
            "{}/ptyra-m34-{name}-{}.sock",
            temp::dir().display(),
            std::process::id()
        );
        let _ = fs::remove_file(&socket);
        let mut command = Command::new(env!("CARGO_BIN_EXE_ptyra"));
        command
            .arg("serve")
            .env("SHELL", shell)
            .env("PTYRA_SKIP_USER_RC", "1")
            .env("PTYRA_GRID_DIR", temp::dir())
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", &state)
            .env_remove("PTYRA_SUDO")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        for (key, value) in env {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("serve");
        let mut first = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut first)
            .unwrap();
        wait_until(|| Path::new(&socket).exists(), "control socket", 15);
        Self { child, socket }
    }

    fn rpc(&self, method: &str, params: &str) -> String {
        let authenticated;
        let params = if method == "view.attach" {
            authenticated = attach::params(&self.socket, params);
            &authenticated
        } else {
            params
        };
        let stream = UnixStream::connect(&self.socket).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .expect("timeout");
        let mut writer = stream.try_clone().expect("clone");
        writeln!(
            writer,
            r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{params}}}"#
        )
        .expect("write");
        let mut line = String::new();
        let _ = BufReader::new(stream).read_line(&mut line);
        line
    }

    fn attach(&self, params: &str) -> String {
        json(&self.rpc("view.attach", params))["result"]["id"]
            .as_str()
            .expect("client id")
            .to_string()
    }

    fn run(&self, command: &str) -> Value {
        self.run_params(serde_json::json!({"command": command, "wait": true, "timeout": 20000}))
    }

    fn run_on(&self, pane: &str, command: &str) -> Value {
        self.run_params(
            serde_json::json!({"pane": pane, "command": command, "wait": true, "timeout": 20000}),
        )
    }

    /// `block.run` once the shell is ready, then gives the lease back.
    fn run_params(&self, params: Value) -> Value {
        let mut ran = String::new();
        wait_until(
            || {
                ran = self.rpc("block.run", &params.to_string());
                ran.contains("\"result\"")
            },
            &format!("block.run {params}"),
            30,
        );
        let release = params
            .get("pane")
            .map(|pane| serde_json::json!({ "pane": pane }).to_string());
        self.rpc("input.release", release.as_deref().unwrap_or("{}"));
        json(&ran)["result"].clone()
    }

    fn blocks(&self) -> Vec<Value> {
        json(&self.rpc("block.list", "{}"))["result"]["blocks"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// The row and column where `needle` shows in `view.frame` text.
    fn find_text(&self, client: &str, needle: &str) -> (usize, usize) {
        let mut found = None;
        wait_until(
            || {
                let frame = json(&self.rpc("view.frame", &format!(r#"{{"client":"{client}"}}"#)));
                let text = frame["result"]["text"].as_str().unwrap_or("").to_string();
                found = text.split('\n').enumerate().find_map(|(row, line)| {
                    line.find(needle)
                        .map(|col| (row, line[..col].chars().count()))
                });
                found.is_some()
            },
            &format!("{needle} on screen"),
            10,
        );
        found.unwrap()
    }

    fn grid(&self) -> UnixStream {
        let path = format!(
            "{}/ptyra-{}.grid.sock",
            temp::dir().display(),
            self.child.id()
        );
        wait_until(|| Path::new(&path).exists(), "grid socket", 15);
        let mut client = UnixStream::connect(&path).expect("grid connect");
        writeln!(client, r#"{{"proto":1,"caps":[]}}"#).unwrap();
        let mut byte = [0u8; 1];
        loop {
            client.read_exact(&mut byte).expect("welcome");
            if byte[0] == b'\n' {
                break;
            }
        }
        client
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        let _ = self.child.wait();
    }
}

fn send(stream: &mut UnixStream, line: &str) {
    writeln!(stream, "{line}").expect("grid write");
}

/// Reads grid frames for a moment, acking each. Returns the last screen as
/// (text, width in cells) per row.
fn last_screen(stream: &mut UnixStream) -> Vec<(String, usize)> {
    let mut screen = Vec::new();
    let mut rows = Vec::new();
    stream
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        let mut len = [0u8; 4];
        if stream.read_exact(&mut len).is_err() {
            continue;
        }
        let mut rest = vec![0u8; u32::from_le_bytes(len) as usize];
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream.read_exact(&mut rest).expect("frame");
        stream
            .set_read_timeout(Some(Duration::from_millis(300)))
            .unwrap();
        let mut raw = len.to_vec();
        raw.extend(rest);
        for frame in decode_all(&raw).unwrap_or_default() {
            let seq = match frame {
                ServerFrame::Snapshot(snap) => {
                    rows = snap.rows;
                    snap.seq
                }
                ServerFrame::GridDiff(diff) => {
                    for span in diff.rows {
                        rows[usize::from(span.y)] = span.cells;
                    }
                    diff.seq
                }
                _ => continue,
            };
            screen = rows
                .iter()
                .map(|row| {
                    let text: String = row
                        .iter()
                        .map(|cell| {
                            if cell.text.is_empty() && cell.width > 0 {
                                " "
                            } else {
                                cell.text.as_str()
                            }
                        })
                        .collect();
                    (text, row.len())
                })
                .collect();
            let _ = writeln!(stream, r#"{{"ack":{seq}}}"#);
        }
    }
    screen
}

fn last_width(stream: &mut UnixStream) -> usize {
    last_screen(stream).first().map_or(0, |row| row.1)
}

fn wait_until(mut ready: impl FnMut() -> bool, message: &str, secs: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(secs) {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("{message}");
}

fn duration_seconds(text: &str) -> Option<u32> {
    text.split_whitespace().find_map(|word| {
        let digits = word.strip_suffix('s')?;
        digits.parse().ok()
    })
}

#[path = "support/view.rs"]
mod view;

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;
