pub mod chunk;
pub mod chunking;
pub mod version;

pub use chunk::{ChunkCounts, DocumentChunk};
pub use version::{DocumentVersion, VersionError};

use super::node::{FsError, FsNode};
use chunking::{chunk_markdown, Chunk};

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
