pub mod chunk;
pub mod chunking;
pub mod sections;
pub mod version;

pub use chunk::{ChunkCounts, DocumentChunk};
pub use version::{DocumentVersion, VersionError};

use super::node::{FsError, FsNode};
use chunking::{chunk_markdown, Chunk};
use uuid::Uuid;

use crate::db::Database;
use crate::fs::FsPath;

/// An [`FsNode`] proven to be a document — the typestate `cat`/`cat_by_id`
/// return, so "is this a document?" is checked exactly once (in [`TryFrom`])
/// instead of re-proven at every content consumer.
///
/// Derefs to the underlying node for `path()`/`tags()`/metadata; adds the
/// behaviors only documents have: guaranteed [`content`](Self::content) and
/// [`chunks`](Self::chunks).
#[derive(Debug, Clone)]
pub struct Document(FsNode);

impl TryFrom<FsNode> for Document {
    type Error = FsError;

    fn try_from(node: FsNode) -> Result<Self, Self::Error> {
        if node.is_document() {
            Ok(Self(node))
        } else {
            Err(FsError::NotADocument(node.path().to_string()))
        }
    }
}

impl std::ops::Deref for Document {
    type Target = FsNode;

    fn deref(&self) -> &FsNode {
        &self.0
    }
}

impl Document {
    /// A document's markdown body. Never `Option` — an empty document is `""`.
    pub fn content(&self) -> &str {
        self.0.content().unwrap_or("")
    }

    /// Chunk the document for embedding (pure — no I/O).
    pub fn chunks(&self) -> Vec<Chunk> {
        chunk_markdown(self.content())
    }

    /// Unwrap back into the plain node.
    pub fn into_node(self) -> FsNode {
        self.0
    }
}

// --- Reads ---

impl Document {
    /// Read the document at `path`, scoped to the user's pack. Folders (real
    /// or virtual) at that path are `NotADocument`.
    pub async fn read(db: &Database, path: &FsPath, user_id: Uuid) -> Result<Self, FsError> {
        let node = sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags WHERE user_id = $1 AND path = $2",
        )
        .bind(user_id)
        .bind(path)
        .fetch_optional(&**db)
        .await?;

        match node {
            Some(n) => Self::try_from(n),
            None => Err(FsError::NotFound(path.to_string())),
        }
    }

    /// Read a document by UUID. **Unscoped** — the returned document carries
    /// its owner in `user_id()`; callers at the HTTP boundary must compare and
    /// return `NotFound` on mismatch. The sync persist loop uses this as-is.
    pub async fn by_id(db: &Database, id: Uuid) -> Result<Self, FsError> {
        let node = sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node_with_tags WHERE id = $1")
            .bind(id)
            .fetch_optional(&**db)
            .await?;

        match node {
            Some(n) => Self::try_from(n),
            None => Err(FsError::NotFound(format!("node {id} not found"))),
        }
    }
}

// --- Locking ---

impl Document {
    /// Freeze the document: content writes, edits, CRDT updates, restores,
    /// and deletion are all refused until [`Self::unlock`]. Idempotent — the
    /// original lock timestamp is kept. Returns the updated document.
    pub async fn lock(self, db: &Database) -> Result<Self, FsError> {
        sqlx::query(
            "UPDATE fs_node SET locked_at = COALESCE(locked_at, NOW()) \
             WHERE id = $1 AND archived_at IS NULL",
        )
        .bind(self.id())
        .execute(&**db)
        .await?;
        Self::by_id(db, self.id()).await
    }

    /// Lift the lock. Idempotent. Returns the updated document.
    pub async fn unlock(self, db: &Database) -> Result<Self, FsError> {
        sqlx::query("UPDATE fs_node SET locked_at = NULL WHERE id = $1")
            .bind(self.id())
            .execute(&**db)
            .await?;
        Self::by_id(db, self.id()).await
    }
}
