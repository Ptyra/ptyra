/// Tauri refuses a command that is missing from either list, and only at run time.
#[test]
fn every_command_is_allowed() {
    let handlers = include_str!("../src/lib.rs")
        .split_once("generate_handler![")
        .and_then(|(_, rest)| rest.split_once(']'))
        .expect("handler list")
        .0;
    let build = include_str!("../build.rs");
    let capabilities = include_str!("../capabilities/default.json");
    let missing: Vec<&str> = handlers
        .split(',')
        .map(|name| name.trim().rsplit("::").next().unwrap())
        .filter(|name| !name.is_empty())
        .filter(|name| {
            !build.contains(&format!("\"{name}\""))
                || !capabilities.contains(&format!("\"allow-{}\"", name.replace('_', "-")))
        })
        .collect();
    assert!(missing.is_empty(), "not allowed to run: {missing:?}");
}
