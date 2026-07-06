use std::collections::BTreeMap;

use pack_core::database::models::FsNode;
use pack_core::database::types::FsPath;
use pack_core::database::Database;
use serde::Deserialize;
use uuid::Uuid;

pub struct TreeEntry {
    pub path: FsPath,
    pub name: String,
    pub depth: usize,
    pub is_folder: bool,
}

/// `?tags=a,b` query param for filtering the file tree.
#[derive(Debug, Default, Deserialize)]
pub struct FilterQuery {
    #[serde(default)]
    pub tags: Option<String>,
}

/// Parse the comma-separated `tags` filter into trimmed, non-empty names.
pub fn parse_filter(q: &FilterQuery) -> Vec<String> {
    pack_api::tags::parse_csv(q.tags.as_deref().unwrap_or(""))
}

/// Load the file tree. When `filter_tags` is non-empty, only nodes whose
/// effective tags (own ∪ inherited from ancestor folders) match are listed;
/// their ancestor folders are still synthesized so matches show in context
/// (a pruned tree). Empty filter → the full tree.
pub async fn load(db: &Database, user_id: Uuid, filter_tags: &[String]) -> Vec<TreeEntry> {
    // Paths + kinds only — the sidebar renders on every /files page and must
    // not haul document content or per-row tag arrays out of the DB.
    let nodes = FsNode::list_paths(db, user_id, filter_tags, false)
        .await
        .unwrap_or_default();

    // Collect: path -> is_folder. Real rows first.
    let mut map: BTreeMap<String, bool> = BTreeMap::new();
    for (path, is_folder) in &nodes {
        map.insert(path.as_str().to_string(), *is_folder);
    }

    // Synthesize virtual ancestor folders.
    let existing: Vec<String> = map.keys().cloned().collect();
    for path in existing {
        let mut segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        segs.pop();
        let mut acc = String::new();
        for s in segs {
            acc.push('/');
            acc.push_str(s);
            map.entry(acc.clone()).or_insert(true);
        }
    }

    map.into_iter()
        .filter_map(|(path, is_folder)| {
            let fs_path = FsPath::new(&path).ok()?;
            let depth = path.matches('/').count().saturating_sub(1);
            let name = fs_path.name().to_string();
            Some(TreeEntry {
                path: fs_path,
                name,
                depth,
                is_folder,
            })
        })
        .collect()
}
