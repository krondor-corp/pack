use crate::fs::tags::TagDefinition;
use crate::fs::FsNode;
use askama::Template;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use serde::Deserialize;

use crate::server::http::auth::RequireUser;
use crate::server::http::html::wrap_bare;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct BrowseQuery {
    #[serde(default)]
    tag: Option<String>,
}

struct DocRow {
    name: String,
    path: String,
    tags: Vec<ChipView>,
    updated: String,
}

struct ChipView {
    name: String,
    color: String,
    is_active: bool,
}

struct TagFacet {
    name: String,
    color: String,
    is_active: bool,
}

#[derive(Template)]
#[template(path = "pages/tags/browse.html")]
struct BrowseTemplate {
    active_tag: Option<String>,
    facets: Vec<TagFacet>,
    docs: Vec<DocRow>,
    empty_reason: Option<&'static str>,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Query(q): Query<BrowseQuery>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let active_tag = q.tag.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let definitions = match TagDefinition::list(user.id(), &state.database).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "tags/browse: failed to list tags");
            return (StatusCode::INTERNAL_SERVER_ERROR, "failed to load tags").into_response();
        }
    };
    let color_for: std::collections::HashMap<String, String> = definitions
        .iter()
        .map(|t| (t.name().to_string(), t.color().to_string()))
        .collect();

    let facets: Vec<TagFacet> = definitions
        .iter()
        .map(|t| TagFacet {
            name: t.name().to_string(),
            color: t.color().to_string(),
            is_active: active_tag == Some(t.name().as_str()),
        })
        .collect();

    let (docs, empty_reason) = match active_tag {
        Some(tag_name) => {
            if !definitions.iter().any(|t| t.name().as_str() == tag_name) {
                (Vec::new(), Some("No such active tag."))
            } else {
                match FsNode::find_by_tags(&state.database, &[tag_name], user.id()).await {
                    Ok(nodes) => {
                        let rows: Vec<DocRow> = nodes
                            .into_iter()
                            .filter(|n| n.is_document() && !n.is_virtual())
                            .map(|n| doc_row(&n, active_tag, &color_for))
                            .collect();
                        let empty = if rows.is_empty() {
                            Some("No documents carry this tag yet.")
                        } else {
                            None
                        };
                        (rows, empty)
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "tags/browse: find_by_tags failed");
                        (Vec::new(), Some("Failed to query documents."))
                    }
                }
            }
        }
        None => (
            Vec::new(),
            Some("Pick a tag from the list above to see matching documents."),
        ),
    };

    let tmpl = BrowseTemplate {
        active_tag: active_tag.map(|s| s.to_string()),
        facets,
        docs,
        empty_reason,
    };
    let html = tmpl.render().unwrap_or_default();
    if headers.contains_key("HX-Request") {
        Html(html).into_response()
    } else {
        Html(wrap_bare("Browse by tag", html)).into_response()
    }
}

fn doc_row(
    node: &FsNode,
    active_tag: Option<&str>,
    color_for: &std::collections::HashMap<String, String>,
) -> DocRow {
    let tags = node
        .tags()
        .iter()
        .map(|name| ChipView {
            color: color_for
                .get(name)
                .cloned()
                .unwrap_or_else(|| "#64748b".to_string()),
            is_active: Some(name.as_str()) == active_tag,
            name: name.clone(),
        })
        .collect();
    DocRow {
        name: node.name().to_string(),
        path: node.path().to_string(),
        tags,
        updated: node.updated_at().format("%Y-%m-%d").to_string(),
    }
}
