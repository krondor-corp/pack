use std::collections::HashSet;

use crate::fs::FsNode;
use askama::Template;
use axum::extract::{Query, State};
use axum::response::{Html, IntoResponse};
use serde::Deserialize;
use uuid::Uuid;

use crate::fs::search::{search_documents, SearchHit};
use crate::server::http::auth::RequireUser;
use crate::server::http::html::{is_htmx, wrap};
use crate::state::AppState;

const SNIPPET_MAX_CHARS: usize = 320;

#[derive(Deserialize)]
pub struct SearchParams {
    #[serde(default)]
    q: String,
    #[serde(default)]
    tags: String,
}

#[derive(Template)]
#[template(path = "pages/search/page.html")]
struct SearchPageTemplate {
    query: String,
    hits: Vec<HitView>,
    error: Option<String>,
    has_query: bool,
    selected_tags: Vec<String>,
    tag_param: String,
}

struct HitView {
    path: String,
    heading_path: String,
    snippet: String,
    score_percent: i32,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let query = params.q.trim().to_string();
    let has_query = !query.is_empty();

    let selected_tags: Vec<String> = pack_api::tags::parse_csv(&params.tags);

    let tag_param = selected_tags.join(",");

    let (hits, error) = if has_query {
        match search_documents(&state.database, &state.ai, &query, Some(50), user.id()).await {
            Ok(raw) => {
                let filtered = if selected_tags.is_empty() {
                    raw
                } else {
                    let slugs: Vec<&str> = selected_tags.iter().map(|s| s.as_str()).collect();
                    // Membership only — don't haul full rows (content included)
                    // out of the DB to build an id set.
                    match FsNode::ids_by_tags(&state.database, &slugs, user.id()).await {
                        Ok(ids) => {
                            let ids: HashSet<Uuid> = ids.into_iter().collect();
                            raw.into_iter()
                                .filter(|h| ids.contains(&h.fs_node_id))
                                .collect()
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "tag filter lookup failed");
                            raw
                        }
                    }
                };
                (
                    filtered.into_iter().take(20).map(HitView::from).collect(),
                    None,
                )
            }
            Err(e) => {
                tracing::warn!(query = %query, error = %e, "search failed");
                (Vec::new(), Some(format!("Search failed: {e}")))
            }
        }
    } else {
        (Vec::new(), None)
    };

    let tmpl = SearchPageTemplate {
        query,
        hits,
        error,
        has_query,
        selected_tags,
        tag_param,
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap("Search", html, user.is_admin())).into_response()
}

impl From<SearchHit> for HitView {
    fn from(hit: SearchHit) -> Self {
        let heading_path = hit.heading_path.join(" › ");
        let snippet = truncate(&hit.content, SNIPPET_MAX_CHARS);
        let score_percent = (hit.score.clamp(0.0, 1.0) * 100.0).round() as i32;
        Self {
            path: hit.path,
            heading_path,
            snippet,
            score_percent,
        }
    }
}

fn truncate(text: &str, max: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max {
        return collapsed;
    }
    let cut: String = collapsed.chars().take(max).collect();
    format!("{cut}…")
}
