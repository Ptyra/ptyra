use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use ptyra::Layout;

fn scratch() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = temp::dir().join(format!("ptyra-layout-{nanos}"));
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::create_dir_all(dir.join(".git")).unwrap();
    dir
}

#[test]
fn ids_are_assigned_by_the_server_and_a_closed_id_is_not_reused() {
    let mut layout = Layout::open("zsh", "/tmp/term.sock", None, true);
    let pane = layout.pane().to_string();
    let workspace = layout.workspace().to_string();
    let tab = layout.tab().to_string();
    assert_ne!(pane, workspace);
    assert_ne!(pane, tab);

    let child = layout.split(&pane, "right").unwrap();
    assert_ne!(child, pane);
    layout.close(&child);
    let again = layout.split(&pane, "right").unwrap();
    assert_ne!(again, child);
    assert_eq!(layout.record(&child).unwrap().id, child);
    assert!(layout.record(&child).unwrap().ended);
    assert_eq!(layout.record(&pane).unwrap().id, pane);
}

#[test]
fn spawn_env_names_the_workspace_tab_pane_and_socket() {
    let layout = Layout::open("zsh", "/tmp/term.sock", None, true);
    let env = layout.spawn_env(layout.pane());
    assert_eq!(
        env.get("PTYRA_WORKSPACE_ID").map(String::as_str),
        Some(layout.workspace())
    );
    assert_eq!(
        env.get("PTYRA_TAB_ID").map(String::as_str),
        Some(layout.tab())
    );
    assert_eq!(
        env.get("PTYRA_PANE_ID").map(String::as_str),
        Some(layout.pane())
    );
    assert_eq!(
        env.get("PTYRA_SOCKET").map(String::as_str),
        Some("/tmp/term.sock")
    );
}

#[test]
fn context_tracks_the_launch_and_an_osc_7_location() {
    let root = scratch();
    let sub = root.join("sub");
    let mut layout = Layout::open("zsh", "/tmp/term.sock", Some(sub.clone()), true);
    let pane = layout.pane().to_string();
    let record = layout.record(&pane).unwrap();
    assert_eq!(record.shell.as_deref(), Some("zsh"));
    assert!(record.integration);
    assert_eq!(record.cwd.as_deref(), Some(sub.to_str().unwrap()));
    assert_eq!(record.repo_root.as_deref(), Some(root.to_str().unwrap()));

    layout.locate(&pane, Some("build".into()), Some("/home/proj".into()));
    let record = layout.record(&pane).unwrap();
    assert_eq!(record.host.as_deref(), Some("build"));
    assert_eq!(record.cwd.as_deref(), Some("/home/proj"));
    assert_eq!(record.shell.as_deref(), Some("zsh"));
    assert!(record.integration);

    // An ssh pane's directory is remote: only its host changes.
    layout.set_ssh(&pane, vec!["box.tail".into()]);
    layout.locate(&pane, Some("box".into()), Some("/home/remote".into()));
    let record = layout.record(&pane).unwrap();
    assert_eq!(record.host.as_deref(), Some("box"));
    assert_eq!(record.cwd.as_deref(), Some("/home/proj"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_missing_pane_id_is_not_someone_elses_focus() {
    let mut layout = Layout::open("zsh", "/tmp/term.sock", None, true);
    let pane = layout.pane().to_string();
    layout.split_with(&pane, "right", true).unwrap();
    assert!(layout.address(None).is_err());
    assert_eq!(layout.address(Some(&pane)).unwrap().id, pane);
}

#[test]
fn the_server_applies_layout_and_focus_stays_put() {
    let mut layout = Layout::open("zsh", "/tmp/term.sock", None, true);
    let pane = layout.pane().to_string();
    let workspace = layout.workspace().to_string();
    let guessed = layout.state();
    let child = layout.split(&pane, "below").unwrap();
    assert_eq!(layout.keyboard(), Some(pane.as_str()));
    assert!(layout.state().panes.iter().any(|item| item.id == child));
    assert!(!guessed.panes.iter().any(|item| item.id == child));
    assert_eq!(layout.updates().len(), 2);

    let moved = layout.split_with(&pane, "right", true).unwrap();
    assert_eq!(layout.keyboard(), Some(moved.as_str()));

    let tab = layout.new_tab(&workspace).unwrap();
    layout.move_pane(&child, &tab).unwrap();
    assert_eq!(layout.record(&child).unwrap().tab.as_str(), tab.as_str());
    assert_eq!(layout.keyboard(), Some(moved.as_str()));

    layout.zoom(&child).unwrap();
    assert!(layout.record(&child).unwrap().zoomed);
    assert_eq!(layout.keyboard(), Some(moved.as_str()));

    let other = layout.new_workspace("notes");
    assert_ne!(other, workspace);
    assert_eq!(layout.workspace_name(&other), Some("notes"));
    assert_eq!(layout.keyboard(), Some(moved.as_str()));

    layout.close(&moved);
    assert!(layout.keyboard().is_none());
    assert!(!layout.record(&child).unwrap().ended);
}

#[test]
fn close_aborts_the_pane_and_wakes_its_waiters() {
    let mut layout = Layout::open("zsh", "/tmp/term.sock", None, true);
    let pane = layout.pane().to_string();
    layout.note_block(&pane, "live", "running");
    layout.note_block(&pane, "old", "finished");
    layout.note_ask(&pane, "ask");
    layout.note_occupant(&pane, "codex");
    layout.note_waiter(&pane, "wait");

    layout.close(&pane);
    let record = layout.record(&pane).unwrap();
    assert_eq!(record.block("live"), Some("aborted"));
    assert_eq!(record.block("old"), Some("finished"));
    assert_eq!(record.ask("ask"), Some("cancelled"));
    assert!(record.occupant.is_none());
    assert!(record.waiter_awake("wait"));
}

#[path = "support/temp.rs"]
mod temp;
