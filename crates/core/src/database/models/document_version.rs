use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::database::Database;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct DocumentVersion {
    pub id: Uuid,
    pub fs_node_id: Uuid,
    pub seq: i64,
    #[serde(skip)]
    pub updates: Vec<u8>,
    pub content_text: String,
    pub author_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, thiserror::Error)]
pub enum VersionError {
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

impl DocumentVersion {
    /// Append a new version row for a dirty flush. Computes the next `seq`
    /// for this fs_node inside the same transaction to stay consistent with
    /// UNIQUE(fs_node_id, seq). Returns the newly-written row.
    pub async fn create(
        db: &Database,
        fs_node_id: Uuid,
        updates: Vec<u8>,
        content_text: String,
        author_id: Option<Uuid>,
    ) -> Result<Self, VersionError> {
        let mut tx = db.begin().await?;

        let next_seq: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM document_version WHERE fs_node_id = $1",
        )
        .bind(fs_node_id)
        .fetch_one(&mut *tx)
        .await?;

        let row: DocumentVersion = sqlx::query_as(
            "INSERT INTO document_version \
                (fs_node_id, seq, updates, content_text, author_id) \
             VALUES ($1, $2, $3, $4, $5) \
             RETURNING *",
        )
        .bind(fs_node_id)
        .bind(next_seq)
        .bind(updates)
        .bind(content_text)
        .bind(author_id)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(row)
    }

    /// List versions for a document, newest first. Omits the `updates` blob
    /// for cheap rendering; call `load_updates` if you need the bytes.
    pub async fn list(db: &Database, fs_node_id: Uuid) -> Result<Vec<Self>, VersionError> {
        let rows = sqlx::query_as(
            "SELECT id, fs_node_id, seq, ''::bytea AS updates, content_text, author_id, created_at \
             FROM document_version \
             WHERE fs_node_id = $1 \
             ORDER BY seq DESC",
        )
        .bind(fs_node_id)
        .fetch_all(&**db)
        .await?;
        Ok(rows)
    }

    /// Load a single version including the `updates` blob.
    pub async fn load(db: &Database, id: Uuid) -> Result<Self, VersionError> {
        let row = sqlx::query_as("SELECT * FROM document_version WHERE id = $1")
            .bind(id)
            .fetch_one(&**db)
            .await?;
        Ok(row)
    }
}
