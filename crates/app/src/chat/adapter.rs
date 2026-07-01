//! Bridge between our canonical `ContentPart` / `ChatMessage` and the rig
//! completion model API. Kept thin on purpose — the runner in `engine.rs`
//! stays provider-agnostic by speaking `AssistantTurn` / `ContentPart`.

use rig::completion::{
    AssistantContent, CompletionResponse, Message as RigMessage, ToolDefinition, Usage,
};
use rig::message::{Text, ToolCall, ToolFunction, ToolResult, ToolResultContent, UserContent};
use rig::OneOrMany;

use crate::database::models::{ChatMessage, ChatMessageRole, ContentPart};
use crate::http::mcp::McpServer;

/// Why the last assistant turn stopped. Derived from the rig response's
/// content (no explicit `stop_reason` field upstream).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// Model emitted at least one tool_use block — runner must execute tools
    /// and re-call the completion.
    ToolUse,
    /// Model ended its turn with no tool calls — loop is done.
    EndTurn,
}

/// A single assistant turn in our canonical shape, as returned by the adapter.
#[derive(Debug, Clone)]
pub struct AssistantTurn {
    pub parts: Vec<ContentPart>,
    pub stop_reason: StopReason,
    pub usage: Usage,
}

impl AssistantTurn {
    /// Convenience: `true` iff the runner should execute tool_use blocks and
    /// continue the loop.
    pub fn requires_tool_execution(&self) -> bool {
        self.stop_reason == StopReason::ToolUse
    }

    /// Iterate tool_use parts (id, name, input) in emission order.
    pub fn tool_uses(&self) -> impl Iterator<Item = (&str, &str, &serde_json::Value)> {
        self.parts.iter().filter_map(|p| match p {
            ContentPart::ToolUse { id, name, input } => Some((id.as_str(), name.as_str(), input)),
            _ => None,
        })
    }
}

/// Convert one persisted `ChatMessage` into a rig `Message`. Assistant messages
/// preserve tool_use blocks as `ToolCall`; Tool-role messages become
/// `Message::User { ToolResult }` (rig models tool results on the user side).
pub fn to_rig_message(msg: &ChatMessage) -> Option<RigMessage> {
    match msg.role() {
        ChatMessageRole::User => {
            let items: Vec<UserContent> = msg
                .parts()
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text { text } => {
                        Some(UserContent::Text(Text { text: text.clone() }))
                    }
                    _ => None,
                })
                .collect();
            OneOrMany::many(items)
                .ok()
                .map(|content| RigMessage::User { content })
        }
        ChatMessageRole::Assistant => {
            let items: Vec<AssistantContent> = msg
                .parts()
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text { text } => {
                        Some(AssistantContent::Text(Text { text: text.clone() }))
                    }
                    ContentPart::ToolUse { id, name, input } => Some(AssistantContent::ToolCall(
                        ToolCall::new(id.clone(), ToolFunction::new(name.clone(), input.clone())),
                    )),
                    _ => None,
                })
                .collect();
            OneOrMany::many(items)
                .ok()
                .map(|content| RigMessage::Assistant { id: None, content })
        }
        ChatMessageRole::Tool => {
            let results: Vec<UserContent> = msg
                .parts()
                .iter()
                .filter_map(|p| match p {
                    ContentPart::ToolResult {
                        tool_use_id,
                        content,
                        ..
                    } => Some(UserContent::ToolResult(ToolResult {
                        id: tool_use_id.clone(),
                        call_id: None,
                        content: OneOrMany::one(ToolResultContent::Text(Text {
                            text: content.clone(),
                        })),
                    })),
                    _ => None,
                })
                .collect();
            OneOrMany::many(results)
                .ok()
                .map(|content| RigMessage::User { content })
        }
    }
}

/// Build rig tool definitions from the MCP server's opt-in tool catalogue.
pub fn to_rig_tools(mcp: &McpServer) -> Vec<ToolDefinition> {
    mcp.list()
        .into_iter()
        .map(|spec| ToolDefinition {
            name: spec["name"].as_str().unwrap_or_default().to_string(),
            description: spec["description"].as_str().unwrap_or_default().to_string(),
            parameters: spec["inputSchema"].clone(),
        })
        .collect()
}

/// Convert a rig completion response into our canonical assistant turn.
/// `ToolCall` blocks become `ContentPart::ToolUse`; plain text stays text.
/// `Reasoning` / `Image` blocks are dropped in Phase 1.
pub fn from_rig_response<T>(resp: CompletionResponse<T>) -> AssistantTurn {
    from_rig_choice(&resp.choice, resp.usage)
}

/// Streaming counterpart: build the same `AssistantTurn` from the
/// post-drain `StreamingCompletionResponse.choice` plus a usage value
/// (streaming responses don't populate `Usage` on the choice itself —
/// the caller pulls it from `response.token_usage()`).
pub fn from_rig_streamed(choice: &OneOrMany<AssistantContent>, usage: Usage) -> AssistantTurn {
    from_rig_choice(choice, usage)
}

fn from_rig_choice(choice: &OneOrMany<AssistantContent>, usage: Usage) -> AssistantTurn {
    let mut parts = Vec::new();
    let mut has_tool = false;
    for item in choice.iter() {
        match item {
            AssistantContent::Text(Text { text }) => {
                parts.push(ContentPart::Text { text: text.clone() });
            }
            AssistantContent::ToolCall(call) => {
                has_tool = true;
                parts.push(ContentPart::ToolUse {
                    id: call.id.clone(),
                    name: call.function.name.clone(),
                    input: call.function.arguments.clone(),
                });
            }
            AssistantContent::Reasoning(_) | AssistantContent::Image(_) => {}
        }
    }
    AssistantTurn {
        parts,
        stop_reason: if has_tool {
            StopReason::ToolUse
        } else {
            StopReason::EndTurn
        },
        usage,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stop_reason_tool_use_when_tool_call_present() {
        let resp: CompletionResponse<()> = CompletionResponse {
            choice: OneOrMany::many(vec![
                AssistantContent::Text(Text {
                    text: "calling".into(),
                }),
                AssistantContent::ToolCall(ToolCall::new(
                    "tool_1".into(),
                    ToolFunction::new("fs_ls".into(), json!({"path": "/"})),
                )),
            ])
            .unwrap(),
            usage: Usage::new(),
            raw_response: (),
            message_id: None,
        };
        let turn = from_rig_response(resp);
        assert_eq!(turn.stop_reason, StopReason::ToolUse);
        assert_eq!(turn.parts.len(), 2);
        assert!(turn.requires_tool_execution());
        let uses: Vec<_> = turn.tool_uses().collect();
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].1, "fs_ls");
    }

    #[test]
    fn stop_reason_end_turn_without_tool_call() {
        let resp: CompletionResponse<()> = CompletionResponse {
            choice: OneOrMany::one(AssistantContent::Text(Text { text: "hi".into() })),
            usage: Usage::new(),
            raw_response: (),
            message_id: None,
        };
        let turn = from_rig_response(resp);
        assert_eq!(turn.stop_reason, StopReason::EndTurn);
        assert!(!turn.requires_tool_execution());
    }
}
