use std::collections::HashMap;

use async_trait::async_trait;
use uuid::Uuid;

use super::types::{Ref, RefEntity, ResolvedRef};

/// Resolves a single entity kind's references in batch, as seen by
/// `viewer`: an entity the viewer may not read is left out, exactly like
/// one that does not exist.
#[async_trait]
pub trait RefResolver: Send + Sync {
    async fn resolve_batch(&self, ids: &[Uuid], viewer: Uuid) -> HashMap<Uuid, ResolvedRef>;
}

/// Composes per-entity resolvers behind a mixed-entity batch API.
///
/// References whose entity has no registered resolver (including
/// `RefEntity::Unknown`) are silently dropped from the output — callers
/// treat the absence as `RefStatus::Missing` at render time.
#[derive(Default)]
pub struct RefRegistry {
    resolvers: HashMap<RefEntity, Box<dyn RefResolver>>,
}

impl RefRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, entity: RefEntity, resolver: Box<dyn RefResolver>) -> &mut Self {
        self.resolvers.insert(entity, resolver);
        self
    }

    pub async fn resolve(&self, refs: &[Ref], viewer: Uuid) -> HashMap<Ref, ResolvedRef> {
        let mut grouped: HashMap<&RefEntity, Vec<Uuid>> = HashMap::new();
        for r in refs {
            grouped.entry(&r.entity).or_default().push(r.id);
        }

        let mut out = HashMap::with_capacity(refs.len());
        for (entity, ids) in grouped {
            let Some(resolver) = self.resolvers.get(entity) else {
                continue;
            };
            let resolved = resolver.resolve_batch(&ids, viewer).await;
            for (id, rr) in resolved {
                out.insert(Ref::new(entity.clone(), id), rr);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::refs::types::RefStatus;

    struct FakeDoc;

    #[async_trait]
    impl RefResolver for FakeDoc {
        async fn resolve_batch(&self, ids: &[Uuid], _viewer: Uuid) -> HashMap<Uuid, ResolvedRef> {
            ids.iter()
                .map(|id| {
                    (
                        *id,
                        ResolvedRef {
                            display: format!("doc-{id}"),
                            href: format!("/files/{id}"),
                            status: RefStatus::Ok,
                            preview: None,
                        },
                    )
                })
                .collect()
        }
    }

    #[tokio::test]
    async fn registry_groups_by_entity() {
        let mut reg = RefRegistry::new();
        reg.register(RefEntity::Doc, Box::new(FakeDoc));

        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();
        let refs = vec![Ref::new(RefEntity::Doc, id1), Ref::new(RefEntity::Doc, id2)];
        let out = reg.resolve(&refs, Uuid::nil()).await;
        assert_eq!(out.len(), 2);
        assert_eq!(out[&refs[0]].status, RefStatus::Ok);
    }

    #[tokio::test]
    async fn unregistered_entity_skipped() {
        let reg = RefRegistry::new();
        let r = Ref::new(RefEntity::Unknown("note".into()), Uuid::new_v4());
        let out = reg.resolve(&[r], Uuid::nil()).await;
        assert!(out.is_empty());
    }
}
