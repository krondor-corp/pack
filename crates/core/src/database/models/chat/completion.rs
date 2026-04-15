use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json as SqlxJson;
use struct_patch::Patch;
use uuid::Uuid;

use crate::database::Database;

/// Lifecycle of an assistant turn. Stored as TEXT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatCompletionStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl ChatCompletionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
}

impl std::fmt::Display for ChatCompletionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for ChatCompletionStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "pending" => Ok(Self::Pending),
            "running" => Ok(Self::Running),
            "succeeded" => Ok(Self::Succeeded),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            other => Err(format!("invalid completion status: {other}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, Patch)]
#[patch(attribute(derive(Debug, Default, Deserialize)))]
pub struct ChatCompletion {
    #[patch(skip)]
    id: Uuid,
    #[patch(skip)]
    thread_id: Uuid,
    status: String,
    model: String,
    prompt_snapshot: SqlxJson<Value>,
    input_tokens: Option<i32>,
    output_tokens: Option<i32>,
    latency_ms: Option<i32>,
    error_kind: Option<String>,
    error_message: Option<String>,
    error_details: Option<SqlxJson<Value>>,
    cancel_requested_at: Option<DateTime<Utc>>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
    #[patch(skip)]
    created_at: DateTime<Utc>,
}

impl ChatCompletion {
    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn thread_id(&self) -> Uuid {
        self.thread_id
    }

    pub fn status(&self) -> ChatCompletionStatus {
        self.status.parse().unwrap_or(ChatCompletionStatus::Pending)
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn prompt_snapshot(&self) -> &Value {
        &self.prompt_snapshot.0
    }

    pub fn input_tokens(&self) -> Option<i32> {
        self.input_tokens
    }

    pub fn output_tokens(&self) -> Option<i32> {
        self.output_tokens
    }

    pub fn latency_ms(&self) -> Option<i32> {
        self.latency_ms
    }

    pub fn error_kind(&self) -> Option<&str> {
        self.error_kind.as_deref()
    }

    pub fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }

    pub fn error_details(&self) -> Option<&Value> {
        self.error_details.as_ref().map(|j| &j.0)
    }

    pub fn cancel_requested_at(&self) -> Option<&DateTime<Utc>> {
        self.cancel_requested_at.as_ref()
    }

    pub fn cancel_requested(&self) -> bool {
        self.cancel_requested_at.is_some()
    }

    pub fn started_at(&self) -> Option<&DateTime<Utc>> {
        self.started_at.as_ref()
    }

    pub fn finished_at(&self) -> Option<&DateTime<Utc>> {
        self.finished_at.as_ref()
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }

    /// Insert a fresh pending completion with the given prompt snapshot.
    pub async fn create(
        thread_id: Uuid,
        model: &str,
        prompt_snapshot: Value,
        db: &Database,
    ) -> Result<Self, sqlx::Error> {
        sqlx::query_as::<_, ChatCompletion>(
            "INSERT INTO chat_completion (thread_id, model, prompt_snapshot) \
             VALUES ($1, $2, $3) RETURNING *",
        )
        .bind(thread_id)
        .bind(model)
        .bind(SqlxJson(prompt_snapshot))
        .fetch_one(&**db)
        .await
    }

    pub async fn find_by_id(id: Uuid, db: &Database) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, ChatCompletion>("SELECT * FROM chat_completion WHERE id = $1")
            .bind(id)
            .fetch_optional(&**db)
            .await
    }

    /// The most recent non-terminal completion for this thread, if any.
    pub async fn find_active_for_thread(
        thread_id: Uuid,
        db: &Database,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, ChatCompletion>(
            "SELECT * FROM chat_completion \
             WHERE thread_id = $1 AND status IN ('pending', 'running') \
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(thread_id)
        .fetch_optional(&**db)
        .await
    }

    pub async fn patch(
        mut self,
        patch: ChatCompletionPatch,
        db: &Database,
    ) -> Result<Self, sqlx::Error> {
        self.apply(patch);
        sqlx::query_as::<_, ChatCompletion>(
            "UPDATE chat_completion SET \
                status = $1, model = $2, prompt_snapshot = $3, \
                input_tokens = $4, output_tokens = $5, latency_ms = $6, \
                error_kind = $7, error_message = $8, error_details = $9, \
                cancel_requested_at = $10, started_at = $11, finished_at = $12 \
             WHERE id = $13 RETURNING *",
        )
        .bind(&self.status)
        .bind(&self.model)
        .bind(&self.prompt_snapshot)
        .bind(self.input_tokens)
        .bind(self.output_tokens)
        .bind(self.latency_ms)
        .bind(&self.error_kind)
        .bind(&self.error_message)
        .bind(&self.error_details)
        .bind(self.cancel_requested_at)
        .bind(self.started_at)
        .bind(self.finished_at)
        .bind(self.id)
        .fetch_one(&**db)
        .await
    }

    /// Mark `cancel_requested_at = NOW()` if not already set.
    pub async fn request_cancel(id: Uuid, db: &Database) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE chat_completion SET cancel_requested_at = NOW() \
             WHERE id = $1 AND cancel_requested_at IS NULL",
        )
        .bind(id)
        .execute(&**db)
        .await?;
        Ok(())
    }
}
