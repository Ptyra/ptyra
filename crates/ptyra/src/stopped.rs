//! Classifies Claude Code session entries without retaining their text.
#[derive(Debug, PartialEq, Eq)]
pub enum Entry {
    Stopped,
    Ended,
    Other,
    Ignored,
}

pub fn entry(line: &str) -> Entry {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
        return Entry::Ignored;
    };
    if value["isSidechain"] == true {
        return Entry::Ignored;
    }
    match value["type"].as_str() {
        Some("user") => {
            let text = value["message"]["content"]
                .as_array()
                .and_then(|items| items.iter().find(|item| item["type"] == "text"));
            if text
                .and_then(|item| item["text"].as_str())
                .is_some_and(|text| text.starts_with("[Request interrupted by user"))
            {
                Entry::Stopped
            } else {
                Entry::Other
            }
        }
        Some("assistant") => Entry::Other,
        Some("system")
            if matches!(
                value["subtype"].as_str(),
                Some("turn_duration" | "stop_hook_summary")
            ) =>
        {
            Entry::Ended
        }
        _ => Entry::Ignored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classifies_session_entries() {
        let stop = json!({"type":"user", "message":{"content":[{"type":"tool_result"}, {"type":"text", "text":"[Request interrupted by user for tool use]"}]}});
        for (value, expected) in [
            (stop.clone(), Entry::Stopped),
            (
                json!({"type":"system","subtype":"turn_duration"}),
                Entry::Ended,
            ),
            (
                json!({"type":"system","subtype":"stop_hook_summary"}),
                Entry::Ended,
            ),
            (
                json!({"type":"assistant","message":stop["message"]}),
                Entry::Other,
            ),
            (
                json!({"type":"user","message":{"content":[{"type":"tool_result","content":"[Request interrupted by user]"}]}}),
                Entry::Other,
            ),
            (
                json!({"type":"user","message":{"content":"[Request interrupted by user]"}}),
                Entry::Other,
            ),
            (
                json!({"type":"user","message":{"content":[{"type":"text","text":"prefix [Request interrupted by user]"}]}}),
                Entry::Other,
            ),
            (
                json!({"type":"user","message":{"content":[{"type":"text","text":"hello"},{"type":"text","text":"[Request interrupted by user]"}]}}),
                Entry::Other,
            ),
            (json!({"type":"system","subtype":"other"}), Entry::Ignored),
        ] {
            assert_eq!(entry(&value.to_string()), expected, "{value}");
            let mut sidechain = value;
            sidechain["isSidechain"] = json!(true);
            assert_eq!(entry(&sidechain.to_string()), Entry::Ignored);
        }
        assert_eq!(entry("not json"), Entry::Ignored);
    }
}
