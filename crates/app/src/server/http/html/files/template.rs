use crate::fs::FsPath;
use askama::Template;
use uuid::Uuid;

use crate::server::http::html::files::tree::{FilterChip, TreeEntry};

#[derive(Template)]
#[template(path = "pages/files/form.html")]
pub struct FileFormTemplate {
    pub file_path: Option<FsPath>,
    pub content: String,
    pub node_id: Uuid,
    pub tree: Vec<TreeEntry>,
    /// Active tag filter for the tree (comma-separated). Empty = unfiltered.
    pub filter_tags: String,
    /// The same filter tags resolved to chips (name + registry color).
    pub filter_chips: Vec<FilterChip>,
    /// Active free-text filter (the palette's committed search). Empty = none.
    pub filter_q: String,
    /// Prebuilt `?tags=…&q=…` suffix tree links carry (empty when unfiltered).
    pub filter_qs: String,
    /// Document is locked against edits (badge + readonly editor).
    pub locked: bool,
    /// The document's own tags (comma-separated). Feeds the tag-editor
    /// island's initial render so tags appear without an RPC round-trip.
    pub own_tags: String,
    /// Tags inherited from ancestor folders (effective − own), comma-separated.
    pub inherited_tags: String,
    pub chunks: Option<ChunksPanel>,
    pub versions: Option<VersionsPanel>,
    pub backlinks: Option<BacklinksPanel>,
}

/// Split a node's tag arrays into the (own, inherited) CSV pair the
/// tag-editor island and its server-rendered skeleton consume.
pub fn tag_csvs(tags: &[String], effective: &[String]) -> (String, String) {
    let inherited: Vec<&str> = effective
        .iter()
        .filter(|t| !tags.contains(t))
        .map(|s| s.as_str())
        .collect();
    (tags.join(","), inherited.join(","))
}

pub struct BacklinksPanel {
    pub entries: Vec<BacklinkView>,
}

pub struct BacklinkView {
    pub path: String,
    pub name: String,
}

pub struct ChunksPanel {
    pub live: Vec<ChunkView>,
    pub archived: Vec<ChunkView>,
}

pub struct ChunkView {
    pub position: i32,
    pub heading_path: String,
    pub content: String,
    pub token_estimate: usize,
    pub archived_at: Option<String>,
}

pub struct VersionsPanel {
    pub entries: Vec<VersionView>,
}

pub struct VersionView {
    pub id: Uuid,
    pub seq: i64,
    pub author: String,
    pub created_at: String,
    pub line_delta: i32,
    pub line_count: usize,
}
