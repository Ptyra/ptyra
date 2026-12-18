pub fn attach(bus: &mut ptyra::Bus) -> String {
    let request = serde_json::json!({"method":"view.attach","params":{"secret":bus.view_secret()}});
    // The test stands in for a human view outside every pane.
    bus.call_from(&request.to_string(), false, false, || true).0
}
pub fn answer(bus: &mut ptyra::Bus, params: &str) -> (String, Vec<u8>) {
    let params = super::view::params(&attach(bus), params);
    bus.call(
        &format!(r#"{{"method":"view.answer","params":{params}}}"#),
        false,
        false,
    )
}
