use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One content block inside a `ChatMessage`. Our canonical shape — templates,
/// events, tests, and the rig adapter all bind to this. New variants are
/// added here as we need them (e.g. `Thinking`, `Image`) without touching the
/// DB schema, since `parts` is JSONB.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text {
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        tool_use_id: String,
        content: String,
        #[serde(default)]
        is_error: bool,
    },
}

impl ContentPart {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }

    /// Concatenate all `Text` blocks in order. Useful for listing / previews.
    pub fn concat_text(parts: &[ContentPart]) -> String {
        let mut out = String::new();
        for p in parts {
            if let ContentPart::Text { text } = p {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(text);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn text_roundtrips_as_tagged_json() {
        let part = ContentPart::text("hi");
        let v = serde_json::to_value(&part).unwrap();
        assert_eq!(v, json!({"type": "text", "text": "hi"}));
        let back: ContentPart = serde_json::from_value(v).unwrap();
        assert_eq!(back, part);
    }

    #[test]
    fn tool_use_roundtrips() {
        let part = ContentPart::ToolUse {
            id: "tool_1".into(),
            name: "fs_cat".into(),
            input: json!({"path": "/notes/a.md"}),
        };
        let back: ContentPart =
            serde_json::from_value(serde_json::to_value(&part).unwrap()).unwrap();
        assert_eq!(back, part);
    }

    #[test]
    fn tool_result_defaults_is_error_false() {
        let raw = json!({
            "type": "tool_result",
            "tool_use_id": "tool_1",
            "content": "ok"
        });
        let part: ContentPart = serde_json::from_value(raw).unwrap();
        match part {
            ContentPart::ToolResult { is_error, .. } => assert!(!is_error),
            _ => panic!("wrong variant"),
        }
    }

    #[test]
    fn concat_text_joins_with_newline() {
        let parts = vec![
            ContentPart::text("a"),
            ContentPart::ToolUse {
                id: "x".into(),
                name: "n".into(),
                input: json!({}),
            },
            ContentPart::text("b"),
        ];
        assert_eq!(ContentPart::concat_text(&parts), "a\nb");
    }
}
