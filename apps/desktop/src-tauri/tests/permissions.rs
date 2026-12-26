/// Tauri refuses a command that is missing from either list, and only at run time.
#[test]
fn every_command_is_allowed() {
    let handlers = include_str!("../src/lib.rs")
        .split_once("generate_handler![")
        .and_then(|(_, rest)| rest.split_once("])"))
        .expect("handler list")
        .0;
    let build = include_str!("../build.rs");
    let capabilities = include_str!("../capabilities/default.json");
    let missing: Vec<&str> = handlers
        .lines()
        .map(|line| line.trim().trim_end_matches(','))
        .filter(|name| !name.is_empty() && !name.starts_with('#'))
        .map(|name| name.rsplit("::").next().unwrap())
        .filter(|name| {
            !build.contains(&format!("\"{name}\""))
                || !capabilities.contains(&format!("\"allow-{}\"", name.replace('_', "-")))
        })
        .collect();
    assert!(missing.is_empty(), "not allowed to run: {missing:?}");
}
