pub fn params(socket: &str, input: &str) -> String {
    let mut value: serde_json::Value = serde_json::from_str(input).unwrap();
    value["secret"] = std::fs::read_to_string(
        std::fs::canonicalize(format!("{socket}.pid"))
            .unwrap()
            .with_file_name("view.secret"),
    )
    .unwrap()
    .into();
    value.to_string()
}
