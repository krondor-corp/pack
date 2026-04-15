use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::types::Json as SqlxJson;
use uuid::Uuid;

use crate::database::models::chat::content::ContentPart;
use crate::database::Database;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatMessageRole {
    User,
    Assistant,
    Tool,
}

impl ChatMessageRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }
}

impl std::fmt::Display for ChatMessageRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for ChatMessageRole {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "user" => Ok(Self::User),
            "assistant" => Ok(Self::Assistant),
            "tool" => Ok(Self::Tool),
            other => Err(format!("invalid message role: {other}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ChatMessage {
    id: Uuid,
    thread_id: Uuid,
    completion_id: Option<Uuid>,
    role: String,
    parts: SqlxJson<Vec<ContentPart>>,
    created_at: DateTime<Utc>,
}

impl ChatMessage {
    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn thread_id(&self) -> Uuid {
        self.thread_id
    }

    pub fn completion_id(&self) -> Option<Uuid> {
        self.completion_id
    }

    pub fn role(&self) -> ChatMessageRole {
        self.role.parse().unwrap_or(ChatMessageRole::User)
    }

    pub fn parts(&self) -> &[ContentPart] {
        &self.parts.0
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }

    /// Convenience: concatenated text of all Text blocks.
    pub fn text(&self) -> String {
        ContentPart::concat_text(&self.parts.0)
    }

    pub async fn append(
        thread_id: Uuid,
        completion_id: Option<Uuid>,
        role: ChatMessageRole,
        parts: Vec<ContentPart>,
        db: &Database,
    ) -> Result<Self, sqlx::Error> {
        sqlx::query_as::<_, ChatMessage>(
            "INSERT INTO chat_message (thread_id, completion_id, role, parts) \
             VALUES ($1, $2, $3, $4) RETURNING *",
        )
        .bind(thread_id)
        .bind(completion_id)
        .bind(role.as_str())
        .bind(SqlxJson(parts))
        .fetch_one(&**db)
        .await
    }

    pub async fn list_for_thread(thread_id: Uuid, db: &Database) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as::<_, ChatMessage>(
            "SELECT * FROM chat_message WHERE thread_id = $1 ORDER BY created_at",
        )
        .bind(thread_id)
        .fetch_all(&**db)
        .await
    }
}
