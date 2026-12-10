//! Workspace wire contracts: what the browser app needs beyond the document
//! ops, to draw the file tree and a document's side views (history,
//! backlinks, chunks). Served over `/rpc` like every other procedure.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::documents::DocumentRef;

/// A tag with its registry color.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TagChip {
    pub name: String,
    pub color: String,
}

pub mod tree {
    use super::*;

    pub const NAME: &str = "get_tree";

    /// The whole file tree, optionally narrowed by a view filter.
    #[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
    pub struct GetTree {
        /// Keep only documents carrying any of these tags (own or inherited).
        #[serde(default)]
        pub tags: Vec<String>,
        /// Keep only documents the search matches.
        #[serde(default)]
        pub q: Option<String>,
    }

    impl crate::Method for GetTree {
        const NAME: &'static str = NAME;
        type Output = GetTreeOutput;
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    pub struct TreeRow {
        pub path: String,
        pub name: String,
        /// 0 for a row at the root.
        pub depth: u32,
        pub is_folder: bool,
        /// A folder's own tags. Empty for documents.
        pub tags: Vec<TagChip>,
    }

    #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
    pub struct GetTreeOutput {
        /// In display order: each folder is followed by its contents.
        pub rows: Vec<TreeRow>,
        /// The tag filter as applied, with colors. Unknown names are dropped.
        pub filter_tags: Vec<TagChip>,
    }
}

pub mod versions {
    use super::*;

    pub const LIST: &str = "list_document_versions";
    pub const RESTORE: &str = "restore_document_version";

    /// A document's saved versions, newest first.
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
    pub struct ListDocumentVersions {
        pub document: DocumentRef,
    }

    impl crate::Method for ListDocumentVersions {
        const NAME: &'static str = LIST;
        type Output = ListDocumentVersionsOutput;
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    pub struct VersionRow {
        pub id: String,
        pub seq: i64,
        /// The author's name, or `—` when the version has none.
        pub author: String,
        pub created_at: String,
        pub line_count: u32,
        /// Lines gained or lost against the version before it.
        pub line_delta: i32,
    }

    #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
    pub struct ListDocumentVersionsOutput {
        pub versions: Vec<VersionRow>,
    }

    /// Make a past version the current content. History only grows: the
    /// restore is saved as a new version.
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
    pub struct RestoreDocumentVersion {
        pub version_id: String,
    }

    impl crate::Method for RestoreDocumentVersion {
        const NAME: &'static str = RESTORE;
        type Output = RestoreDocumentVersionOutput;
    }

    #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
    pub struct RestoreDocumentVersionOutput {
        pub id: String,
        pub path: String,
    }
}

pub mod backlinks {
    use super::*;

    pub const NAME: &str = "list_document_backlinks";

    /// The documents that reference this one.
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
    pub struct ListDocumentBacklinks {
        pub document: DocumentRef,
    }

    impl crate::Method for ListDocumentBacklinks {
        const NAME: &'static str = NAME;
        type Output = ListDocumentBacklinksOutput;
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    pub struct Backlink {
        pub id: String,
        pub path: String,
        pub name: String,
    }

    #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
    pub struct ListDocumentBacklinksOutput {
        pub backlinks: Vec<Backlink>,
    }
}

pub mod chunks {
    use super::*;

    pub const NAME: &str = "list_document_chunks";

    /// A document's indexed chunks: what search sees for it.
    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
    pub struct ListDocumentChunks {
        pub document: DocumentRef,
    }

    impl crate::Method for ListDocumentChunks {
        const NAME: &'static str = NAME;
        type Output = ListDocumentChunksOutput;
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    pub struct ChunkRow {
        pub position: i32,
        pub heading_path: Vec<String>,
        pub content: String,
        pub token_estimate: u32,
        /// False until the chunk's vector has been written.
        pub embedded: bool,
        /// Set on a chunk a later edit replaced.
        pub archived_at: Option<String>,
    }

    #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
    pub struct ListDocumentChunksOutput {
        pub chunks: Vec<ChunkRow>,
    }
}

pub use backlinks::{Backlink, ListDocumentBacklinks, ListDocumentBacklinksOutput};
pub use chunks::{ChunkRow, ListDocumentChunks, ListDocumentChunksOutput};
pub use tree::{GetTree, GetTreeOutput, TreeRow};
pub use versions::{
    ListDocumentVersions, ListDocumentVersionsOutput, RestoreDocumentVersion,
    RestoreDocumentVersionOutput, VersionRow,
};
