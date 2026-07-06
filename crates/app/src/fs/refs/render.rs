//! Markdown → HTML render pipeline with inline reference rewriting.
//!
//! Three passes over a pulldown-cmark event stream:
//!
//! 1. **Collect** — every `Start(Link | Image)` whose href parses as a
//!    reference is pulled into a set.
//! 2. **Resolve** — the set is batch-resolved via the provided
//!    [`RefRegistry`] into a per-document [`RefCache`].
//! 3. **Rewrite** — the event stream is re-walked, reference links get
//!    their `dest_url` replaced with the resolved href and are wrapped in
//!    a `<span class="ref ref-<entity>" data-ref-status="…" data-ref-id=
//!    "…">` so downstream CSS / htmx can decorate them.
//!
//! Non-reference links (external URLs, relative paths) are passed through
//! untouched. Malformed or unregistered references render with their
//! original `ref:…` href intact (producing a visually broken link, which
//! is the intended failure mode — no sanitization required).

use pulldown_cmark::{html, CowStr, Event, Parser, Tag, TagEnd};

use super::parse::parse;
use super::resolver::{RefCache, RefRegistry};
use super::types::{Ref, RefStatus};

/// Rendering configuration.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    /// If true, wrap every reference link in a `<span class="ref …">` that
    /// carries entity, status, and id attributes. Disable for plain-text
    /// exports where the span noise is unwelcome.
    pub decorate: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self { decorate: true }
    }
}

/// Output of [`render_document`].
#[derive(Debug, Clone)]
pub struct RenderedDoc {
    /// Rendered HTML. Safe to embed inside a document body.
    pub html: String,
    /// Every reference that appeared in the document, in source order.
    /// Useful for building a sidebar of backlinks or pre-warming caches
    /// for related docs.
    pub refs: Vec<Ref>,
}

/// Render markdown to HTML, resolving any `ref:<entity>:<uuid>` links via
/// the registry.
pub async fn render_document(
    markdown: &str,
    registry: &RefRegistry,
    opts: &RenderOptions,
) -> RenderedDoc {
    let events: Vec<Event<'_>> = Parser::new(markdown).collect();

    let refs: Vec<Ref> = events
        .iter()
        .filter_map(|e| match e {
            Event::Start(Tag::Link { dest_url, .. })
            | Event::Start(Tag::Image { dest_url, .. }) => parse(dest_url),
            _ => None,
        })
        .collect();

    let mut cache = RefCache::new();
    cache.populate(registry, &refs).await;

    let mut transformed: Vec<Event<'_>> = Vec::with_capacity(events.len() + refs.len() * 2);
    let mut link_ref_stack: Vec<Option<Ref>> = Vec::new();

    for ev in events {
        match ev {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                if let Some(r) = parse(&dest_url) {
                    let resolved = cache.get(&r);
                    let (new_dest, status): (CowStr<'_>, &str) = match resolved {
                        Some(rr) if rr.status == RefStatus::Ok => {
                            (CowStr::from(rr.href.clone()), "ok")
                        }
                        Some(rr) if rr.status == RefStatus::Unauthorized => {
                            (CowStr::from(rr.href.clone()), "unauthorized")
                        }
                        _ => (dest_url, "missing"),
                    };
                    if opts.decorate {
                        transformed.push(Event::Html(CowStr::from(open_span(&r, status))));
                    }
                    transformed.push(Event::Start(Tag::Link {
                        link_type,
                        dest_url: new_dest,
                        title,
                        id,
                    }));
                    link_ref_stack.push(Some(r));
                } else {
                    link_ref_stack.push(None);
                    transformed.push(Event::Start(Tag::Link {
                        link_type,
                        dest_url,
                        title,
                        id,
                    }));
                }
            }
            Event::End(TagEnd::Link) => {
                let was_ref = link_ref_stack.pop().flatten().is_some();
                transformed.push(Event::End(TagEnd::Link));
                if was_ref && opts.decorate {
                    transformed.push(Event::Html(CowStr::from("</span>")));
                }
            }
            other => transformed.push(other),
        }
    }

    let mut html_out = String::with_capacity(markdown.len() * 2);
    html::push_html(&mut html_out, transformed.into_iter());

    RenderedDoc {
        html: html_out,
        refs,
    }
}

fn open_span(r: &Ref, status: &str) -> String {
    format!(
        "<span class=\"ref ref-{entity}\" data-ref-status=\"{status}\" data-ref-entity=\"{entity}\" data-ref-id=\"{id}\">",
        entity = r.entity,
        status = status,
        id = r.id,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::refs::resolver::RefResolver;
    use crate::fs::refs::types::{RefEntity, ResolvedRef};
    use async_trait::async_trait;
    use std::collections::HashMap;
    use uuid::Uuid;

    struct FakeDocResolver;

    #[async_trait]
    impl RefResolver for FakeDocResolver {
        async fn resolve_batch(&self, ids: &[Uuid]) -> HashMap<Uuid, ResolvedRef> {
            ids.iter()
                .map(|id| {
                    (
                        *id,
                        ResolvedRef {
                            display: format!("doc-{id}"),
                            href: format!("/files/resolved/{id}"),
                            status: RefStatus::Ok,
                            preview: None,
                        },
                    )
                })
                .collect()
        }
    }

    fn registry_with_doc() -> RefRegistry {
        let mut reg = RefRegistry::new();
        reg.register(RefEntity::Doc, Box::new(FakeDocResolver));
        reg
    }

    #[tokio::test]
    async fn external_links_pass_through() {
        let reg = RefRegistry::new();
        let md = "see [google](https://google.com)";
        let out = render_document(md, &reg, &RenderOptions::default()).await;
        assert!(out.html.contains("href=\"https://google.com\""));
        assert!(out.refs.is_empty());
        assert!(!out.html.contains("class=\"ref"));
    }

    #[tokio::test]
    async fn registered_ref_is_rewritten_and_decorated() {
        let reg = registry_with_doc();
        let id = Uuid::new_v4();
        let md = format!("see [auth](ref:doc:{id})");
        let out = render_document(&md, &reg, &RenderOptions::default()).await;
        assert!(out.html.contains(&format!("/files/resolved/{id}")));
        assert!(out.html.contains("data-ref-status=\"ok\""));
        assert!(out.html.contains("data-ref-entity=\"doc\""));
        assert_eq!(out.refs.len(), 1);
    }

    #[tokio::test]
    async fn unresolved_ref_marked_missing_with_original_href() {
        let reg = RefRegistry::new();
        let id = Uuid::new_v4();
        let md = format!("see [auth](ref:doc:{id})");
        let out = render_document(&md, &reg, &RenderOptions::default()).await;
        assert!(out.html.contains(&format!("ref:doc:{id}")));
        assert!(out.html.contains("data-ref-status=\"missing\""));
    }

    #[tokio::test]
    async fn malformed_ref_treated_as_external_link() {
        let reg = RefRegistry::new();
        let md = "see [broken](ref:doc:not-a-uuid)";
        let out = render_document(md, &reg, &RenderOptions::default()).await;
        assert!(out.html.contains("ref:doc:not-a-uuid"));
        assert!(!out.html.contains("class=\"ref"));
        assert!(out.refs.is_empty());
    }

    #[tokio::test]
    async fn multiple_refs_collected_in_order() {
        let reg = registry_with_doc();
        let id1 = Uuid::new_v4();
        let id2 = Uuid::new_v4();
        let md = format!("[a](ref:doc:{id1}) and [b](ref:doc:{id2})");
        let out = render_document(&md, &reg, &RenderOptions::default()).await;
        assert_eq!(out.refs.len(), 2);
        assert_eq!(out.refs[0].id, id1);
        assert_eq!(out.refs[1].id, id2);
    }

    #[tokio::test]
    async fn decorate_disabled_suppresses_span() {
        let reg = registry_with_doc();
        let id = Uuid::new_v4();
        let md = format!("[a](ref:doc:{id})");
        let out = render_document(&md, &reg, &RenderOptions { decorate: false }).await;
        assert!(!out.html.contains("<span"));
        assert!(out.html.contains(&format!("/files/resolved/{id}")));
    }
}
