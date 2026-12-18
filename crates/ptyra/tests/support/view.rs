pub fn params(attachment: &str, input: &str) -> String {
    let reply: serde_json::Value = serde_json::from_str(attachment).unwrap();
    let mut params: serde_json::Value = serde_json::from_str(input).unwrap();
    params["client"] = reply["result"]["id"].clone();
    params["token"] = reply["result"]["token"].clone();
    params.to_string()
}
