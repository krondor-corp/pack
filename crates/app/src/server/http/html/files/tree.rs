use std::collections::{BTreeMap, HashSet};

use crate::ai_ml::Ai;
use crate::db::Database;
use crate::fs::search::search_documents;
use crate::fs::tags::TagDefinition;
use crate::fs::FsNode;
use crate::fs::FsPath;
use serde::Deserialize;
use uuid::Uuid;

/// How many search hits bound the tree when a `q` filter is active — a view
/// filter, not a ranking, so it should cover everything plausibly relevant.
const Q_FILTER_POOL: u32 = 500;

pub struct TreeEntry {
    pub path: FsPath,
    pub name: String,
    pub depth: usize,
    pub is_folder: bool,
    /// A folder's OWN tags (name + registry color) — rendered as dots on the
    /// row and edited in place via the tag popover. Empty for documents.
    pub tags: Vec<FilterChip>,
}

/// `?tags=a,b&q=...` query params: the persistent view filter. Composed by
/// the ⌘K palette, carried through every tree link, held until cleared.
#[derive(Debug, Default, Deserialize)]
pub struct FilterQuery {
    #[serde(default)]
    pub tags: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
}

impl FilterQuery {
    /// The free-text half of the filter, trimmed; empty = no text filter.
    pub fn q(&self) -> &str {
        self.q.as_deref().unwrap_or("").trim()
    }
}

/// Parse the comma-separated `tags` filter into trimmed, non-empty names.
pub fn parse_filter(q: &FilterQuery) -> Vec<String> {
    pack_api::tags::parse_csv(q.tags.as_deref().unwrap_or(""))
}

/// Load the file tree. When `filter_tags` is non-empty, only nodes whose
/// effective tags (own ∪ inherited from ancestor folders) match are listed;
/// when `q` is non-empty, only documents the hybrid search matches survive.
/// Ancestor folders are still synthesized so matches show in context (a
/// pruned tree). Empty filter → the full tree.
pub async fn load(
    db: &Database,
    ai: &Ai,
    user_id: Uuid,
    filter_tags: &[String],
    q: &str,
) -> Vec<TreeEntry> {
    // Paths + kinds only — the sidebar renders on every /files page and must
    // not haul document content or per-row tag arrays out of the DB.
    let nodes = FsNode::list_paths(db, user_id, filter_tags, false)
        .await
        .unwrap_or_default();

    // Text filter: the set of document paths the hybrid search reaches.
    // (Query embeddings are LRU-cached in fs::search, so navigating within
    // an active filter doesn't re-hit the embeddings API per click.)
    let q_paths: Option<HashSet<String>> = if q.is_empty() {
        None
    } else {
        match search_documents(db, ai, q, Some(Q_FILTER_POOL), user_id).await {
            Ok(hits) => Some(hits.into_iter().map(|h| h.path).collect()),
            Err(_) => Some(HashSet::new()),
        }
    };

    // Folders' own tags, for the row dots + in-place editor.
    let folder_tags: std::collections::HashMap<String, Vec<String>> =
        sqlx::query_as::<_, (String, Vec<String>)>(
            "SELECT path, tags FROM fs_node_with_tags \
             WHERE user_id = $1 AND type = 'folder' AND archived_at IS NULL",
        )
        .bind(user_id)
        .fetch_all(&**db)
        .await
        .unwrap_or_default()
        .into_iter()
        .collect();
    let registry = TagDefinition::list(user_id, db).await.unwrap_or_default();
    let color_of = |name: &str| -> String {
        registry
            .iter()
            .find(|d| d.name().as_str() == name)
            .map(|d| d.color().to_string())
            .unwrap_or_else(|| "hsl(30 5% 50%)".to_string())
    };

    // Collect: path -> is_folder. Real rows first.
    let mut map: BTreeMap<String, bool> = BTreeMap::new();
    for (path, is_folder) in &nodes {
        if let (Some(allowed), false) = (&q_paths, *is_folder) {
            if !allowed.contains(path.as_str()) {
                continue;
            }
        }
        if *is_folder && q_paths.is_some() {
            // Folders re-materialize below from surviving documents only.
            continue;
        }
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
            let tags = if is_folder {
                folder_tags
                    .get(&path)
                    .map(|names| {
                        names
                            .iter()
                            .map(|n| FilterChip {
                                name: n.clone(),
                                color: color_of(n),
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            Some(TreeEntry {
                path: fs_path,
                name,
                depth,
                is_folder,
                tags,
            })
        })
        .collect()
}

/// Percent-encode a query-string value (RFC 3986 unreserved set kept).
pub fn urlencode(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            _ => {
                let mut buf = [0u8; 4];
                let bytes = c.encode_utf8(&mut buf).as_bytes();
                bytes.iter().map(|b| format!("%{b:02X}")).collect()
            }
        })
        .collect()
}

/// Build the `?tags=…&q=…` suffix every tree link carries so the active view
/// filter survives navigation. Empty filter → empty string.
pub fn filter_query_string(tags_csv: &str, q: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !tags_csv.is_empty() {
        parts.push(format!("tags={}", urlencode(tags_csv)));
    }
    if !q.is_empty() {
        parts.push(format!("q={}", urlencode(q)));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

/// A resolved filter-strip chip: tag name + its registry color.
pub struct FilterChip {
    pub name: String,
    pub color: String,
}

/// Resolve the active tag filter into chips carrying registry colors.
pub async fn filter_chips(db: &Database, user_id: Uuid, tags: &[String]) -> Vec<FilterChip> {
    if tags.is_empty() {
        return Vec::new();
    }
    let registry = TagDefinition::list(user_id, db).await.unwrap_or_default();
    tags.iter()
        .map(|t| {
            let color = registry
                .iter()
                .find(|d| d.name().as_str().eq_ignore_ascii_case(t))
                .map(|d| d.color().to_string())
                .unwrap_or_else(|| "hsl(30 5% 50%)".to_string());
            FilterChip {
                name: t.clone(),
                color,
            }
        })
        .collect()
}
