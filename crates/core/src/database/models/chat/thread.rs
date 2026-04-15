use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use struct_patch::Patch;
use uuid::Uuid;

use crate::database::Database;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, Patch)]
#[patch(attribute(derive(Debug, Default, Deserialize)))]
pub struct ChatThread {
    #[patch(skip)]
    id: Uuid,
    #[patch(skip)]
    user_id: Uuid,
    title: String,
    archived_at: Option<DateTime<Utc>>,
    #[patch(skip)]
    created_at: DateTime<Utc>,
    #[patch(skip)]
    updated_at: DateTime<Utc>,
}

impl ChatThread {
    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn user_id(&self) -> Uuid {
        self.user_id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn archived_at(&self) -> Option<&DateTime<Utc>> {
        self.archived_at.as_ref()
    }

    pub fn is_archived(&self) -> bool {
        self.archived_at.is_some()
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }

    pub fn updated_at(&self) -> &DateTime<Utc> {
        &self.updated_at
    }

    pub async fn create(user_id: Uuid, db: &Database) -> Result<Self, sqlx::Error> {
        sqlx::query_as::<_, ChatThread>("INSERT INTO chat_thread (user_id) VALUES ($1) RETURNING *")
            .bind(user_id)
            .fetch_one(&**db)
            .await
    }

    pub async fn find_by_id(id: Uuid, db: &Database) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, ChatThread>("SELECT * FROM chat_thread WHERE id = $1")
            .bind(id)
            .fetch_optional(&**db)
            .await
    }

    pub async fn list_for_user(user_id: Uuid, db: &Database) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as::<_, ChatThread>(
            "SELECT * FROM chat_thread \
             WHERE user_id = $1 AND archived_at IS NULL \
             ORDER BY updated_at DESC",
        )
        .bind(user_id)
        .fetch_all(&**db)
        .await
    }

    pub async fn patch(
        mut self,
        patch: ChatThreadPatch,
        db: &Database,
    ) -> Result<Self, sqlx::Error> {
        self.apply(patch);
        sqlx::query_as::<_, ChatThread>(
            "UPDATE chat_thread SET title = $1, archived_at = $2, updated_at = NOW() \
             WHERE id = $3 RETURNING *",
        )
        .bind(&self.title)
        .bind(self.archived_at)
        .bind(self.id)
        .fetch_one(&**db)
        .await
    }

    pub async fn archive(self, db: &Database) -> Result<Self, sqlx::Error> {
        self.patch(
            ChatThreadPatch {
                title: None,
                archived_at: Some(Some(Utc::now())),
            },
            db,
        )
        .await
    }
}
