//! Concrete [`RefResolver`] and [`RefSearch`] implementations for pg-fs
//! documents.
//!
//! Both adapters are read-only against the `fs_node` table. They are
//! intentionally written directly in terms of `sqlx` here (rather than
//! through new `FsNode::…` helpers) so ownership of `fs_node.rs` stays
//! with its author — only the table, not the module, is a shared read
//! surface.

use std::collections::HashMap;

use async_trait::async_trait;
use uuid::Uuid;

use super::resolver::RefResolver;
use super::search::{RefSearch, RefSearchHit};
use super::types::{RefStatus, ResolvedRef};
use crate::db::Database;

/// Resolve `ref:doc:<uuid>` references against the pg-fs `fs_node` table.
///
/// A resolved doc ref renders as:
/// - `display`: the document's filename (trailing segment of its path).
/// - `href`: `/files/<full-path>`.
/// - `status`: `Ok` for an existing document, `Missing` otherwise.
/// - `preview`: `None` in v1. A future revision may attach a trimmed
///   content snippet for hover cards.
pub struct DocResolver {
    db: Database,
}

impl DocResolver {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

#[async_trait]
impl RefResolver for DocResolver {
    async fn resolve_batch(&self, ids: &[Uuid], viewer: Uuid) -> HashMap<Uuid, ResolvedRef> {
        if ids.is_empty() {
            return HashMap::new();
        }

        let rows: Vec<(Uuid, String, String)> = match sqlx::query_as(
            "SELECT id, path, type FROM fs_node \
             WHERE id = ANY($1) AND user_id = $2 AND archived_at IS NULL",
        )
        .bind(ids)
        .bind(viewer)
        .fetch_all(&*self.db)
        .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, "DocResolver: failed to batch-resolve docs");
                return HashMap::new();
            }
        };

        let mut out = HashMap::with_capacity(rows.len());
        for (id, path, node_type) in rows {
            if node_type != "document" {
                continue;
            }
            let display = path
                .rsplit_once('/')
                .map(|(_, name)| name.to_string())
                .unwrap_or_else(|| path.clone());
            out.insert(
                id,
                ResolvedRef {
                    display,
                    href: format!("/files{path}"),
                    status: RefStatus::Ok,
                    preview: None,
                },
            );
        }
        out
    }
}

/// Search documents by path fragment.
///
/// v1 uses a case-insensitive `LIKE` match against `fs_node.path`. The
/// underlying query can be upgraded to trigram similarity (`pg_trgm`)
/// without changing this interface.
pub struct DocSearch {
    db: Database,
}

impl DocSearch {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

#[async_trait]
impl RefSearch for DocSearch {
    async fn search(&self, query: &str, limit: usize, viewer: Uuid) -> Vec<RefSearchHit> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        let pattern = format!("%{}%", escape_like(trimmed));
        let limit = limit.min(50) as i64;

        let rows: Vec<(Uuid, String)> = match sqlx::query_as(
            r#"
            SELECT id, path
            FROM fs_node
            WHERE user_id = $4 AND type = 'document' AND archived_at IS NULL
              AND path ILIKE $1 ESCAPE '\'
            ORDER BY
                -- Rank: exact-name match > path-prefix match > substring
                CASE WHEN lower(path) = lower($2) THEN 0
                     WHEN lower(path) LIKE lower($2) || '%' THEN 1
                     ELSE 2
                END,
                length(path),
                path
            LIMIT $3
            "#,
        )
        .bind(&pattern)
        .bind(trimmed)
        .bind(limit)
        .bind(viewer)
        .fetch_all(&*self.db)
        .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, "DocSearch: query failed");
                return Vec::new();
            }
        };

        let total = rows.len();
        rows.into_iter()
            .enumerate()
            .map(|(rank, (id, path))| {
                let display = path
                    .rsplit_once('/')
                    .map(|(_, name)| name.to_string())
                    .unwrap_or_else(|| path.clone());
                // Monotonic descending score — callers only compare within
                // one resolver.
                let score = 1.0 - (rank as f32 / total.max(1) as f32);
                RefSearchHit {
                    id,
                    resolved: ResolvedRef {
                        display,
                        href: format!("/files{path}"),
                        status: RefStatus::Ok,
                        preview: Some(path.clone()),
                    },
                    score,
                }
            })
            .collect()
    }
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_like_passes_safe_chars() {
        assert_eq!(escape_like("auth design"), "auth design");
    }

    #[test]
    fn escape_like_escapes_wildcards() {
        assert_eq!(escape_like("100% off"), "100\\% off");
        assert_eq!(escape_like("my_doc"), "my\\_doc");
        assert_eq!(escape_like("a\\b"), "a\\\\b");
    }
}
