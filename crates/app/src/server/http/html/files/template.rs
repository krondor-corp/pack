use crate::fs::FsPath;
use askama::Template;
use uuid::Uuid;

use crate::server::http::html::files::tree::TreeEntry;

#[derive(Template)]
#[template(path = "pages/files/form.html")]
pub struct FileFormTemplate {
    pub file_path: Option<FsPath>,
    pub content: String,
    pub node_id: Uuid,
    pub tree: Vec<TreeEntry>,
    /// Active tag filter for the tree (comma-separated, raw for the input box).
    /// Empty = unfiltered.
    pub filter_tags: String,
    /// Document is locked against edits (badge + readonly editor).
    pub locked: bool,
    pub chunks: Option<ChunksPanel>,
    pub versions: Option<VersionsPanel>,
    pub backlinks: Option<BacklinksPanel>,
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
