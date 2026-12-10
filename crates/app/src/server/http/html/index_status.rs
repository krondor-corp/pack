//! View model shared by the two indexing status pages (`/settings/jobs`
//! for the caller's documents, `/_admin/jobs` for everyone's).

use uuid::Uuid;

use crate::db::Database;
use crate::fs::index::{self, IndexStats, PendingDocument};

const PENDING_LIMIT: i64 = 50;

/// One document that is not fully indexed, formatted for display.
pub struct PendingRow {
    pub path: String,
    /// `failed`, `text` (waiting to be chunked) or `embedding`.
    pub state: &'static str,
    pub label: &'static str,
    pub updated_at: String,
    pub error: Option<String>,
    pub attempts: i32,
    pub retry_at: Option<String>,
}

impl From<PendingDocument> for PendingRow {
    fn from(doc: PendingDocument) -> Self {
        let (state, label) = if doc.embed_error.is_some() {
            ("failed", "Embedding failed")
        } else if doc.text_pending {
            ("pending", "Waiting to be chunked")
        } else {
            ("running", "Waiting for vectors")
        };
        Self {
            path: doc.path,
            state,
            label,
            updated_at: doc.updated_at.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
            error: doc.embed_error,
            attempts: doc.embed_attempts,
            retry_at: doc
                .embed_retry_at
                .map(|t| t.format("%Y-%m-%d %H:%M:%S UTC").to_string()),
        }
    }
}

/// Load the counts and the pending list, for one user or for everyone. A
/// failed read renders as an empty page with `error` set, never as zeroes
/// that look healthy.
pub async fn load(
    db: &Database,
    user_id: Option<Uuid>,
) -> (IndexStats, Vec<PendingRow>, Option<String>) {
    let stats = match index::stats(db, user_id).await {
        Ok(stats) => stats,
        Err(e) => {
            tracing::error!(error = %e, "index status: stats query failed");
            return (
                IndexStats::default(),
                Vec::new(),
                Some("Could not read index status.".to_string()),
            );
        }
    };
    match index::pending_documents(db, user_id, PENDING_LIMIT).await {
        Ok(rows) => (
            stats,
            rows.into_iter().map(PendingRow::from).collect(),
            None,
        ),
        Err(e) => {
            tracing::error!(error = %e, "index status: pending query failed");
            (
                stats,
                Vec::new(),
                Some("Could not read pending documents.".to_string()),
            )
        }
    }
}
