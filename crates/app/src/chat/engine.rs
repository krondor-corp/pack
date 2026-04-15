//! Streaming completion runner. Drives the tool-use loop for one
//! `ChatCompletion`: read thread history → stream from the model publishing
//! text deltas as they arrive → execute any tool_use blocks against
//! `AppState.tools` → append tool_result messages → re-stream until the
//! model stops → persist usage + mark terminal.
//!
//! Text deltas are published via `ChatEvent::TextDelta` keyed by
//! `completion_id`; the final assistant message row lands on stream end
//! and fires `MessageAppended`, which supersedes the streaming placeholder.

use std::time::Instant;

use chrono::Utc;
use rig::completion::{
    CompletionError, CompletionModel as _, CompletionRequestBuilder, GetTokenUsage,
};
use rig::streaming::StreamedAssistantContent;
use serde_json::Value;
use tokio_stream::StreamExt as _;
use uuid::Uuid;

use crate::database::models::{
    ChatCompletion, ChatCompletionPatch, ChatCompletionStatus, ChatError, ChatMessage,
    ChatMessageRole, ContentPart, User,
};
use crate::events::{AppEvent, ChatEvent, Envelope, Scope};
use crate::http::mcp::{ToolError, ToolRegistry};
use crate::state::AppState;

use super::adapter::{from_rig_streamed, to_rig_message, to_rig_tools, StopReason};

/// Safety cap so a pathological tool loop can't run forever.
const MAX_ITERATIONS: usize = 10;
/// Anthropic requires max_tokens. Sane default for Phase 1.
const DEFAULT_MAX_TOKENS: u64 = 4096;

/// System prompt — orients the model around the pg-fs document store and the
/// tool set it has to explore it. Kept compact; tool descriptions carry their
/// own per-call instructions.
const SYSTEM_PROMPT: &str = "You are Pack, an assistant embedded in a personal knowledge base \
    backed by a PostgreSQL virtual filesystem (pg-fs). The user's notes, documents, \
    and tagged artefacts live under paths like /notes/…, /docs/…. When a user \
    question could be answered from their documents, prefer using your tools over \
    guessing:\n\
    - `search_documents` — semantic search across all indexed chunks. Your go-to \
      for \"what did I write about X?\" questions. Pass `tags` (case-insensitive; \
      friendly names fine) to narrow to a topic.\n\
    - `fs_ls`, `fs_cat`, `fs_stat` — traverse and read the filesystem when you \
      know or can guess the path.\n\
    - `fs_find_by_tags` — list documents carrying specific tags (no query).\n\
    - `list_tags` — discover what tags exist before calling tag-filtered tools.\n\
    Cite specific documents by path when you use them. If a search returns nothing \
    relevant, say so rather than fabricating a document that doesn't exist.";

/// Errors the runner may surface to its caller. Most runner failures are
/// *also* persisted onto the `chat_completion` row (so the UI can show them);
/// returning them here lets the caller log with tracing.
#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
    #[error("completion not found: {0}")]
    CompletionNotFound(Uuid),
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("chat: {0}")]
    Chat(#[from] ChatError),
    #[error("model provider: {0}")]
    Provider(String),
    #[error("tool: {0}")]
    Tool(String),
    #[error("max iterations ({0}) exceeded before end_turn")]
    MaxIterations(usize),
}

impl From<CompletionError> for RunnerError {
    fn from(e: CompletionError) -> Self {
        RunnerError::Provider(e.to_string())
    }
}

impl From<ToolError> for RunnerError {
    fn from(e: ToolError) -> Self {
        RunnerError::Tool(e.to_string())
    }
}

pub struct CompletionRunner<'a> {
    pub state: &'a AppState,
}

impl<'a> CompletionRunner<'a> {
    pub fn new(state: &'a AppState) -> Self {
        Self { state }
    }

    /// Drive the tool-use loop for `completion_id` on behalf of `user`. Marks
    /// the completion `Running`, loops until `EndTurn` or a hard error, then
    /// persists terminal state. All persistence is on the `chat_completion` +
    /// `chat_message` tables — nothing is kept in memory past return.
    pub async fn run(
        &self,
        completion_id: Uuid,
        user: &User,
    ) -> Result<ChatCompletion, RunnerError> {
        let db = &self.state.database;
        let started = Instant::now();

        // Load the row we're driving.
        let completion = ChatCompletion::find_by_id(completion_id, db)
            .await?
            .ok_or(RunnerError::CompletionNotFound(completion_id))?;
        let thread_id = completion.thread_id();
        let model_name = completion.model().to_string();

        // Transition to Running.
        let running_patch = ChatCompletionPatch {
            status: Some(ChatCompletionStatus::Running.as_str().to_string()),
            started_at: Some(Some(Utc::now())),
            ..Default::default()
        };
        let completion = completion.patch(running_patch, db).await?;
        self.publish_completion(user.id(), &completion);

        // Drive the loop.
        match self
            .drive_loop(thread_id, completion_id, &model_name, user)
            .await
        {
            Ok(totals) => {
                let patch = ChatCompletionPatch {
                    status: Some(ChatCompletionStatus::Succeeded.as_str().to_string()),
                    input_tokens: Some(Some(totals.input_tokens)),
                    output_tokens: Some(Some(totals.output_tokens)),
                    latency_ms: Some(Some(started.elapsed().as_millis() as i32)),
                    finished_at: Some(Some(Utc::now())),
                    ..Default::default()
                };
                let done = completion.patch(patch, db).await?;
                self.publish_completion(user.id(), &done);
                Ok(done)
            }
            Err(err) => {
                let (kind, message) = classify_error(&err);
                let patch = ChatCompletionPatch {
                    status: Some(ChatCompletionStatus::Failed.as_str().to_string()),
                    error_kind: Some(Some(kind.to_string())),
                    error_message: Some(Some(message)),
                    latency_ms: Some(Some(started.elapsed().as_millis() as i32)),
                    finished_at: Some(Some(Utc::now())),
                    ..Default::default()
                };
                if let Ok(failed) = completion.patch(patch, db).await {
                    self.publish_completion(user.id(), &failed);
                }
                Err(err)
            }
        }
    }

    fn publish_message(&self, user_id: Uuid, thread_id: Uuid, message_id: Uuid) {
        self.state.events.publish(Envelope {
            scope: Scope::User(user_id),
            event: AppEvent::Chat(ChatEvent::MessageAppended {
                thread_id,
                message_id,
            }),
        });
    }

    fn publish_completion(&self, user_id: Uuid, completion: &ChatCompletion) {
        self.state.events.publish(Envelope {
            scope: Scope::User(user_id),
            event: AppEvent::Chat(ChatEvent::CompletionUpdated {
                thread_id: completion.thread_id(),
                completion_id: completion.id(),
                status: completion.status().as_str().to_string(),
            }),
        });
    }

    fn publish_text_delta(
        &self,
        user_id: Uuid,
        thread_id: Uuid,
        completion_id: Uuid,
        delta: String,
    ) {
        self.state.events.publish(Envelope {
            scope: Scope::User(user_id),
            event: AppEvent::Chat(ChatEvent::TextDelta {
                thread_id,
                completion_id,
                delta,
            }),
        });
    }

    async fn drive_loop(
        &self,
        thread_id: Uuid,
        completion_id: Uuid,
        model_name: &str,
        user: &User,
    ) -> Result<TurnTotals, RunnerError> {
        let db = &self.state.database;
        let tools = to_rig_tools(&self.state.tools);
        let mut totals = TurnTotals::default();

        for _ in 0..MAX_ITERATIONS {
            // Rebuild the rig request from fresh DB state each iteration —
            // cheap, avoids drift, and keeps the loop resumable if we ever
            // background it.
            let history = ChatMessage::list_for_thread(thread_id, db).await?;
            let request = build_request(self.state, &history, &tools, model_name)?;

            // Stream the model response. Text chunks fan out to subscribers
            // via `TextDelta` immediately; we still let the rig stream
            // accumulate the final `choice` so we can persist tool_use
            // blocks and the full text in one assistant message at the end.
            let mut stream = self.state.ai.completion.stream(request).await?;
            while let Some(chunk) = stream.next().await {
                // Other variants (ToolCall(Delta), Reasoning(Delta), Final,
                // MessageId) are accumulated by the rig stream and surface
                // via `stream.choice` / `stream.response` after drain.
                if let StreamedAssistantContent::Text(t) = chunk? {
                    if !t.text.is_empty() {
                        self.publish_text_delta(user.id(), thread_id, completion_id, t.text);
                    }
                }
            }
            let usage = stream
                .response
                .as_ref()
                .and_then(|r| r.token_usage())
                .unwrap_or_default();
            let turn = from_rig_streamed(&stream.choice, usage);
            totals.add(
                turn.usage.input_tokens as i32,
                turn.usage.output_tokens as i32,
            );

            // Persist the assistant message exactly as returned (text +
            // tool_use parts in emission order).
            if !turn.parts.is_empty() {
                let msg = ChatMessage::append(
                    thread_id,
                    None,
                    ChatMessageRole::Assistant,
                    turn.parts.clone(),
                    db,
                )
                .await?;
                self.publish_message(user.id(), thread_id, msg.id());
            }

            if turn.stop_reason != StopReason::ToolUse {
                return Ok(totals);
            }

            // Execute each tool_use in-process and append a single tool-role
            // message carrying all tool_result parts (matches Anthropic's
            // preferred shape of one user turn per round of tool results).
            let mut result_parts = Vec::new();
            for (tool_id, tool_name, input) in turn.tool_uses() {
                let result =
                    execute_tool(&self.state.tools, tool_name, user, input, self.state).await;
                let (text, is_error) = match result {
                    Ok(v) => (tool_result_text(&v), false),
                    Err(e) => (e.to_string(), true),
                };
                result_parts.push(ContentPart::ToolResult {
                    tool_use_id: tool_id.to_string(),
                    content: text,
                    is_error,
                });
            }

            if !result_parts.is_empty() {
                let msg =
                    ChatMessage::append(thread_id, None, ChatMessageRole::Tool, result_parts, db)
                        .await?;
                self.publish_message(user.id(), thread_id, msg.id());
            }
        }

        Err(RunnerError::MaxIterations(MAX_ITERATIONS))
    }
}

#[derive(Default, Debug, Clone, Copy)]
struct TurnTotals {
    input_tokens: i32,
    output_tokens: i32,
}

impl TurnTotals {
    fn add(&mut self, input: i32, output: i32) {
        self.input_tokens = self.input_tokens.saturating_add(input);
        self.output_tokens = self.output_tokens.saturating_add(output);
    }
}

fn build_request(
    state: &AppState,
    history: &[ChatMessage],
    tools: &[rig::completion::ToolDefinition],
    model_name: &str,
) -> Result<rig::completion::CompletionRequest, RunnerError> {
    let mut messages: Vec<rig::completion::Message> =
        history.iter().filter_map(to_rig_message).collect();
    if messages.is_empty() {
        return Err(RunnerError::Chat(ChatError::InvalidState(
            "thread has no renderable messages".into(),
        )));
    }
    // rig's builder requires a "prompt" (final message). Split the last
    // message off of history; everything else becomes chat_history.
    let prompt = messages.pop().expect("non-empty per check above");
    let builder = CompletionRequestBuilder::new(state.ai.completion.clone(), prompt)
        .preamble(SYSTEM_PROMPT.to_string())
        .messages(messages)
        .tools(tools.to_vec())
        .max_tokens(DEFAULT_MAX_TOKENS)
        .model(model_name);
    Ok(builder.build())
}

async fn execute_tool(
    registry: &ToolRegistry,
    name: &str,
    user: &User,
    input: &Value,
    state: &AppState,
) -> Result<Value, RunnerError> {
    registry
        .call(name, user, input, state)
        .await
        .map_err(Into::into)
}

/// Flatten the MCP tool envelope `{ content: [{type:"text", text: ...}], isError }`
/// into a single string the model can ingest. Non-text blocks get best-effort
/// JSON fallback so nothing silently disappears.
fn tool_result_text(value: &Value) -> String {
    if let Some(arr) = value.get("content").and_then(Value::as_array) {
        let mut out = String::new();
        for block in arr {
            if block.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(t) = block.get("text").and_then(Value::as_str) {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(t);
                    continue;
                }
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&block.to_string());
        }
        if !out.is_empty() {
            return out;
        }
    }
    value.to_string()
}

fn classify_error(err: &RunnerError) -> (&'static str, String) {
    match err {
        RunnerError::Provider(m) => ("provider", m.clone()),
        RunnerError::Tool(m) => ("tool", m.clone()),
        RunnerError::MaxIterations(n) => ("max_iterations", format!("exceeded {n}")),
        RunnerError::CompletionNotFound(_) => ("not_found", err.to_string()),
        RunnerError::Db(_) => ("db", err.to_string()),
        RunnerError::Chat(_) => ("chat", err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tool_result_text_flattens_text_blocks() {
        let v = json!({
            "content": [
                {"type": "text", "text": "hello"},
                {"type": "text", "text": "world"}
            ],
            "isError": false
        });
        assert_eq!(tool_result_text(&v), "hello\nworld");
    }

    #[test]
    fn tool_result_text_falls_back_to_json_for_unknown_blocks() {
        let v = json!({
            "content": [
                {"type": "image", "data": "abc"}
            ]
        });
        let text = tool_result_text(&v);
        assert!(text.contains("image"), "got {text}");
    }

    #[test]
    fn tool_result_text_falls_back_when_no_content_array() {
        let v = json!({"raw": "x"});
        assert_eq!(tool_result_text(&v), v.to_string());
    }

    #[test]
    fn classify_error_covers_provider_and_tool() {
        let (kind, _) = classify_error(&RunnerError::Provider("x".into()));
        assert_eq!(kind, "provider");
        let (kind, _) = classify_error(&RunnerError::Tool("x".into()));
        assert_eq!(kind, "tool");
        let (kind, _) = classify_error(&RunnerError::MaxIterations(5));
        assert_eq!(kind, "max_iterations");
    }
}
