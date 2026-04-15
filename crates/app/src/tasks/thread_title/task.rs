//! `GenerateThreadTitleTask` — one-shot background job that asks Claude
//! Haiku for a short human title summarising the thread's first user
//! message, then patches `chat_thread.title`.
//!
//! Uses a **separate, hardcoded haiku model** (`claude-haiku-4-5-20251001`)
//! constructed locally in the worker — never shares `state.ai.completion`.
//! This is load-bearing: the chat model is expensive (and slower) and must
//! not be used for a trivial 4–6 word title. A dedicated per-task model
//! makes it impossible to accidentally route this through the chat client.

use apalis::prelude::*;
use apalis_postgres::PostgresStorage;
use rig::client::CompletionClient;
use rig::completion::{CompletionModel as _, CompletionRequestBuilder};
use rig::providers::anthropic;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::models::{
    ChatMessage, ChatMessageRole, ChatThread, ChatThreadPatch, ContentPart,
};
use crate::database::Database;
use crate::events::{AppEvent, ChatEvent, Envelope, Scope};
use crate::state::AppState;
use crate::tasks::{Task, TaskContext};

/// Cheap, fast model for thread-title generation. Hardcoded so this path can
/// never accidentally bill against the chat model.
const HAIKU_MODEL: &str = "claude-haiku-4-5-20251001";
/// Default title new threads carry; we only auto-generate when the title
/// still matches this (user renames take precedence).
const DEFAULT_TITLE: &str = "New chat";
/// Tight ceiling for the one-shot completion — we want a handful of words.
const MAX_TOKENS: u64 = 40;
/// Safety ceiling on the returned string after trim/collapse.
const MAX_TITLE_LEN: usize = 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateThreadTitleTask {
    pub thread_id: Uuid,
    pub user_id: Uuid,
}

impl GenerateThreadTitleTask {
    pub fn new(thread_id: Uuid, user_id: Uuid) -> Self {
        Self { thread_id, user_id }
    }
}

impl Task for GenerateThreadTitleTask {
    const WORKER_NAME: &'static str = "thread_title";

    fn register(monitor: Monitor, ctx: &TaskContext) -> Monitor {
        let pool = (*ctx.db).clone();
        let state = ctx.state.clone();
        monitor.register(move |_| {
            let storage: PostgresStorage<GenerateThreadTitleTask> = PostgresStorage::new(&pool);
            WorkerBuilder::new(Self::WORKER_NAME)
                .backend(storage)
                .data(state.clone())
                .build(run)
        })
    }

    async fn push(self, db: &Database) -> Result<(), anyhow::Error> {
        let mut storage: PostgresStorage<GenerateThreadTitleTask> = PostgresStorage::new(db);
        storage.push(self).await?;
        Ok(())
    }
}

async fn run(task: GenerateThreadTitleTask, state: Data<AppState>) {
    let thread_id = task.thread_id;
    let db = &state.database;

    let thread = match ChatThread::find_by_id(thread_id, db).await {
        Ok(Some(t)) => t,
        Ok(None) => {
            tracing::warn!(%thread_id, "thread_title: thread not found");
            return;
        }
        Err(e) => {
            tracing::error!(error = %e, %thread_id, "thread_title: load failed");
            return;
        }
    };

    if thread.title() != DEFAULT_TITLE {
        tracing::debug!(%thread_id, current = thread.title(), "thread_title: already titled, skipping");
        return;
    }
    if thread.user_id() != task.user_id {
        tracing::warn!(%thread_id, "thread_title: user_id mismatch, skipping");
        return;
    }

    let opener = match first_user_text(thread_id, db).await {
        Ok(Some(text)) => text,
        Ok(None) => {
            tracing::debug!(%thread_id, "thread_title: no user message yet, skipping");
            return;
        }
        Err(e) => {
            tracing::error!(error = %e, %thread_id, "thread_title: load messages failed");
            return;
        }
    };

    let title = match generate_title(&opener).await {
        Ok(t) => t,
        Err(e) => {
            tracing::error!(error = %e, %thread_id, "thread_title: generation failed");
            return;
        }
    };
    let title = clean_title(&title);
    if title.is_empty() {
        tracing::warn!(%thread_id, "thread_title: empty title after cleanup, skipping");
        return;
    }

    let patch = ChatThreadPatch {
        title: Some(title.clone()),
        ..Default::default()
    };
    match thread.patch(patch, db).await {
        Ok(_) => {
            tracing::info!(%thread_id, %title, "thread_title: updated");
            state.events.publish(Envelope {
                scope: Scope::User(task.user_id),
                event: AppEvent::Chat(ChatEvent::ThreadTitleUpdated {
                    thread_id,
                    title: title.clone(),
                }),
            });
        }
        Err(e) => tracing::error!(error = %e, %thread_id, "thread_title: patch failed"),
    }
}

async fn first_user_text(thread_id: Uuid, db: &Database) -> Result<Option<String>, sqlx::Error> {
    let messages = ChatMessage::list_for_thread(thread_id, db).await?;
    for m in messages {
        if matches!(m.role(), ChatMessageRole::User) {
            for p in m.parts() {
                if let ContentPart::Text { text } = p {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        return Ok(Some(trimmed.to_string()));
                    }
                }
            }
        }
    }
    Ok(None)
}

async fn generate_title(opener: &str) -> Result<String, anyhow::Error> {
    let api_key = std::env::var("ANTHROPIC_API_KEY")
        .map_err(|_| anyhow::anyhow!("ANTHROPIC_API_KEY not set"))?;
    // Bound the outbound Anthropic call so a stalled stream can't wedge the
    // task worker indefinitely (T-053).
    let http = rig::http_client::ReqwestClient::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| anyhow::anyhow!("reqwest client build: {e}"))?;
    let client = anthropic::Client::builder()
        .http_client(http)
        .api_key(&api_key)
        .build()
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let model = client.completion_model(HAIKU_MODEL);

    let prompt = format!(
        "Summarize this chat opener in 4–6 words, Title Case, no trailing punctuation, no quotes. \
         Just the title — no preamble, no explanation.\n\n\
         Opener: {}",
        truncate_chars(opener, 500)
    );

    let request = CompletionRequestBuilder::new(model.clone(), prompt)
        .max_tokens(MAX_TOKENS)
        .model(HAIKU_MODEL)
        .build();
    let response = model
        .completion(request)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let mut out = String::new();
    for choice in response.choice.iter() {
        if let rig::completion::AssistantContent::Text(t) = choice {
            out.push_str(&t.text);
        }
    }
    Ok(out)
}

fn clean_title(raw: &str) -> String {
    let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let stripped =
        collapsed.trim_matches(|c: char| c == '"' || c == '\'' || c == '.' || c == '!' || c == '?');
    let chars: String = stripped.chars().take(MAX_TITLE_LEN).collect();
    chars.trim().to_string()
}

fn truncate_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_title_collapses_and_strips() {
        assert_eq!(clean_title("  Hello   World  "), "Hello World");
        assert_eq!(clean_title("\"Quoted Title\""), "Quoted Title");
        assert_eq!(
            clean_title("Title Ends With Period."),
            "Title Ends With Period"
        );
        assert_eq!(clean_title("  !What?  "), "What");
    }

    #[test]
    fn clean_title_caps_length() {
        let long = "x".repeat(200);
        assert_eq!(clean_title(&long).len(), MAX_TITLE_LEN);
    }

    #[test]
    fn clean_title_empty_input() {
        assert_eq!(clean_title(""), "");
        assert_eq!(clean_title("   "), "");
    }

    #[test]
    fn truncate_chars_handles_unicode() {
        assert_eq!(truncate_chars("héllo", 3), "hél");
        assert_eq!(truncate_chars("short", 100), "short");
    }
}
