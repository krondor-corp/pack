//! Name/path-oriented search over references.
//!
//! Resolution (UUID → `ResolvedRef`) is only half the story. The editor
//! also needs the inverse: given a user's partial query (e.g. `"auth"`,
//! `"design/au"`, `"@ali"`), return candidate entities ranked by relevance
//! so the user can pick one and insert the corresponding
//! `[label](ref:<entity>:<uuid>)` link.
//!
//! This module defines the search surface. Concrete implementations — e.g.
//! `DocSearch` using `fs_node.path ILIKE` or trigram similarity — land in
//! later tasks.

use async_trait::async_trait;
use uuid::Uuid;

use super::types::{Ref, RefEntity, ResolvedRef};

/// One search result, ready for the editor to insert or render in a
/// dropdown.
#[derive(Debug, Clone, PartialEq)]
pub struct RefSearchHit {
    /// The underlying id. Combined with the entity it forms a full [`Ref`].
    pub id: Uuid,
    /// The resolved presentation: display label, concrete href, status,
    /// optional preview.
    pub resolved: ResolvedRef,
    /// A monotonically-larger score means "better match". Scale is
    /// resolver-defined — callers should only compare hits from the same
    /// resolver.
    pub score: f32,
}

impl RefSearchHit {
    /// Combine with the owning entity to produce the canonical [`Ref`] the
    /// editor should embed.
    pub fn to_ref(&self, entity: RefEntity) -> Ref {
        Ref::new(entity, self.id)
    }
}

/// Per-entity search. One implementation per kind (`DocSearch`,
/// `UserSearch`, …); implementations choose how to interpret the query
/// string (substring, trigram, prefix on path segments, etc.).
#[async_trait]
pub trait RefSearch: Send + Sync {
    /// Return up to `limit` candidate hits for `query`. The query is the
    /// raw user input after any trigger character (e.g. `@`, `[[`) has
    /// been stripped by the editor.
    ///
    /// Implementations should:
    /// - Treat empty/whitespace-only queries as "no results" or "recent",
    ///   their choice.
    /// - Enforce visibility — never return entities the caller lacks read
    ///   access to.
    /// - Cap scoring cost: this is called on every keystroke.
    async fn search(&self, query: &str, limit: usize, viewer: Uuid) -> Vec<RefSearchHit>;
}

/// Composes per-entity [`RefSearch`] implementations. The UI can either
/// target a single entity (`registry.search_one(RefEntity::Doc, q, 10)`)
/// or fan out across multiple kinds for a unified dropdown
/// (`registry.search_all(&[Doc, User], q, 5)`).
#[derive(Default)]
pub struct RefSearchRegistry {
    searchers: std::collections::HashMap<RefEntity, Box<dyn RefSearch>>,
}

impl RefSearchRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, entity: RefEntity, searcher: Box<dyn RefSearch>) -> &mut Self {
        self.searchers.insert(entity, searcher);
        self
    }

    /// Search a single entity kind. Returns an empty vec if the entity has
    /// no registered searcher.
    pub async fn search_one(
        &self,
        entity: &RefEntity,
        query: &str,
        limit: usize,
        viewer: Uuid,
    ) -> Vec<RefSearchHit> {
        match self.searchers.get(entity) {
            Some(s) => s.search(query, limit, viewer).await,
            None => Vec::new(),
        }
    }

    /// Fan out across multiple entity kinds. Returns `(entity, hit)` pairs
    /// so callers can build the final [`Ref`]. Per-entity order is
    /// preserved; cross-entity ranking is left to the caller.
    pub async fn search_all(
        &self,
        entities: &[RefEntity],
        query: &str,
        limit_per_kind: usize,
        viewer: Uuid,
    ) -> Vec<(RefEntity, RefSearchHit)> {
        let mut out = Vec::new();
        for entity in entities {
            let hits = self.search_one(entity, query, limit_per_kind, viewer).await;
            out.extend(hits.into_iter().map(|h| (entity.clone(), h)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::refs::types::RefStatus;

    struct FakeDocSearch;

    #[async_trait]
    impl RefSearch for FakeDocSearch {
        async fn search(&self, query: &str, limit: usize, _viewer: Uuid) -> Vec<RefSearchHit> {
            if query.is_empty() {
                return Vec::new();
            }
            (0..limit.min(3))
                .map(|i| {
                    let id = Uuid::new_v4();
                    RefSearchHit {
                        id,
                        resolved: ResolvedRef {
                            display: format!("{query}-result-{i}"),
                            href: format!("/files/{id}"),
                            status: RefStatus::Ok,
                            preview: None,
                        },
                        score: 1.0 - (i as f32 * 0.1),
                    }
                })
                .collect()
        }
    }

    #[tokio::test]
    async fn search_one_empty_query_returns_nothing() {
        let mut reg = RefSearchRegistry::new();
        reg.register(RefEntity::Doc, Box::new(FakeDocSearch));
        let hits = reg.search_one(&RefEntity::Doc, "", 10, Uuid::nil()).await;
        assert!(hits.is_empty());
    }

    #[tokio::test]
    async fn search_one_returns_ranked_hits() {
        let mut reg = RefSearchRegistry::new();
        reg.register(RefEntity::Doc, Box::new(FakeDocSearch));
        let hits = reg
            .search_one(&RefEntity::Doc, "auth", 10, Uuid::nil())
            .await;
        assert_eq!(hits.len(), 3);
        assert!(hits[0].score > hits[1].score);
    }

    #[tokio::test]
    async fn search_all_fans_out() {
        let mut reg = RefSearchRegistry::new();
        reg.register(RefEntity::Doc, Box::new(FakeDocSearch));
        // User has no searcher — expect only Doc hits in output.
        let hits = reg
            .search_all(&[RefEntity::Doc, RefEntity::User], "auth", 2, Uuid::nil())
            .await;
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().all(|(e, _)| *e == RefEntity::Doc));
    }

    #[tokio::test]
    async fn search_hit_builds_full_ref() {
        let mut reg = RefSearchRegistry::new();
        reg.register(RefEntity::Doc, Box::new(FakeDocSearch));
        let hits = reg.search_one(&RefEntity::Doc, "x", 1, Uuid::nil()).await;
        let hit = &hits[0];
        let r = hit.to_ref(RefEntity::Doc);
        assert_eq!(r.entity, RefEntity::Doc);
        assert_eq!(r.id, hit.id);
    }

    #[tokio::test]
    async fn unregistered_entity_returns_empty() {
        let reg = RefSearchRegistry::new();
        let hits = reg.search_one(&RefEntity::Doc, "x", 10, Uuid::nil()).await;
        assert!(hits.is_empty());
    }
}
