use std::collections::{BTreeMap, HashMap, HashSet};

use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::tags::DEFAULT_COLOR;
use pack_api::workspace::{GetTreeOutput, TagChip, TreeRow};

use crate::fs::search::search_chunks;
use crate::fs::tags::TagDefinition;
use crate::fs::FsNode;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::workspace::tree::GetTree;

/// How many search hits bound the tree when a `q` filter is active: a view
/// filter, not a ranking, so it should cover everything plausibly relevant.
const Q_FILTER_POOL: u32 = 500;

#[async_trait]
impl Procedure for GetTree {
    fn description() -> &'static str {
        "The whole file tree as display rows, each folder followed by its contents. `tags` \
         keeps only documents carrying any of them (own or inherited); `q` keeps only documents \
         the search matches. Folders that hold a surviving document are kept so matches show \
         in place."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "tags": { "type": "array", "items": { "type": "string" } },
                "q": { "type": "string" }
            },
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<GetTreeOutput, ProcedureError> {
        let db = &ctx.state.database;
        let user_id = ctx.user.id();
        let q = self.q.as_deref().unwrap_or("").trim();

        let registry = TagDefinition::list(user_id, db)
            .await
            .map_err(|e| ProcedureError::Internal(e.to_string()))?;
        let chip = |name: &str| TagChip {
            name: name.to_string(),
            color: registry
                .iter()
                .find(|d| d.name().as_str() == name)
                .map(|d| d.color().to_string())
                .unwrap_or_else(|| DEFAULT_COLOR.to_string()),
        };

        // Only registered names filter; an unknown one would match nothing.
        let filter_tags: Vec<TagChip> = self
            .tags
            .iter()
            .filter(|t| registry.iter().any(|d| d.name().as_str() == t.as_str()))
            .map(|t| chip(t))
            .collect();
        let filter_names: Vec<String> = filter_tags.iter().map(|c| c.name.clone()).collect();
        let filtered = !filter_names.is_empty() || !q.is_empty();

        // Paths and kinds only: the tree is drawn on every page.
        let nodes = FsNode::list_paths(db, user_id, &filter_names, false).await?;

        let q_paths: Option<HashSet<String>> = if q.is_empty() {
            None
        } else {
            let hits = search_chunks(db, &ctx.state.ai, q, Some(Q_FILTER_POOL), user_id)
                .await
                .map_err(|_| ProcedureError::Internal("search failed".to_string()))?;
            Some(hits.into_iter().map(|h| h.path).collect())
        };

        let folder_tags: HashMap<String, Vec<String>> = sqlx::query_as::<_, (String, Vec<String>)>(
            "SELECT path, tags FROM fs_node_with_tags WHERE user_id = $1 AND type = 'folder'",
        )
        .bind(user_id)
        .fetch_all(&**db)
        .await
        .map_err(|e| ProcedureError::Internal(e.to_string()))?
        .into_iter()
        .collect();

        // path -> is_folder. Under a filter, folders come back only as the
        // ancestors of surviving documents.
        let mut map: BTreeMap<String, bool> = BTreeMap::new();
        for (path, is_folder) in &nodes {
            if *is_folder {
                if !filtered {
                    map.insert(path.as_str().to_string(), true);
                }
                continue;
            }
            if let Some(allowed) = &q_paths {
                if !allowed.contains(path.as_str()) {
                    continue;
                }
            }
            map.insert(path.as_str().to_string(), false);
        }
        let documents: Vec<String> = map.keys().cloned().collect();
        for path in documents {
            let mut ancestor = String::new();
            let mut segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            segments.pop();
            for segment in segments {
                ancestor.push('/');
                ancestor.push_str(segment);
                map.entry(ancestor.clone()).or_insert(true);
            }
        }

        Ok(GetTreeOutput {
            rows: display_order(map)
                .into_iter()
                .map(|(path, is_folder)| TreeRow {
                    name: path.rsplit('/').next().unwrap_or_default().to_string(),
                    depth: path.matches('/').count().saturating_sub(1) as u32,
                    tags: if is_folder {
                        folder_tags
                            .get(&path)
                            .map(|names| names.iter().map(|n| chip(n)).collect())
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    },
                    is_folder,
                    path,
                })
                .collect(),
            filter_tags,
        })
    }
}

/// Order rows so each folder is directly followed by its contents, siblings
/// by name. Sorting whole path strings gets this wrong: `/a.md` sorts
/// between `/a` and `/a/b`.
fn display_order(map: BTreeMap<String, bool>) -> Vec<(String, bool)> {
    let mut rows: Vec<(Vec<String>, String, bool)> = map
        .into_iter()
        .map(|(path, is_folder)| {
            let key = path
                .split('/')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            (key, path, is_folder)
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows.into_iter().map(|(_, path, f)| (path, f)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_followed_by_its_contents_not_by_a_sibling_file() {
        let map: BTreeMap<String, bool> = [
            ("/a".to_string(), true),
            ("/a.md".to_string(), false),
            ("/a/b.md".to_string(), false),
            ("/a-z".to_string(), true),
        ]
        .into_iter()
        .collect();
        let order: Vec<String> = display_order(map).into_iter().map(|(p, _)| p).collect();
        assert_eq!(order, ["/a", "/a/b.md", "/a-z", "/a.md"]);
    }
}
