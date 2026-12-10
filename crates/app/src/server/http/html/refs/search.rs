use crate::fs::refs::{Ref, RefEntity, RefStatus};
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Json};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::server::http::auth::RequireUser;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default = "default_kind")]
    kind: String,
    #[serde(default)]
    q: String,
    #[serde(default = "default_limit")]
    limit: usize,
}

fn default_kind() -> String {
    "doc".to_string()
}

fn default_limit() -> usize {
    10
}

#[derive(Serialize)]
pub struct SearchResponse {
    hits: Vec<SearchItem>,
}

#[derive(Serialize)]
pub struct SearchItem {
    entity: String,
    id: Uuid,
    display: String,
    href: String,
    status: &'static str,
    preview: Option<String>,
    score: f32,
    r#ref: String,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> impl IntoResponse {
    let entity = RefEntity::parse(&q.kind);
    let limit = q.limit.clamp(1, 50);

    let hits = state
        .ref_search
        .search_one(&entity, &q.q, limit, user.id())
        .await;

    let items: Vec<SearchItem> = hits
        .into_iter()
        .map(|h| {
            let r = Ref::new(entity.clone(), h.id);
            SearchItem {
                entity: entity.to_string(),
                id: h.id,
                display: h.resolved.display,
                href: h.resolved.href,
                status: status_str(&h.resolved.status),
                preview: h.resolved.preview,
                score: h.score,
                r#ref: r.to_href(),
            }
        })
        .collect();

    Json(SearchResponse { hits: items }).into_response()
}

fn status_str(s: &RefStatus) -> &'static str {
    match s {
        RefStatus::Ok => "ok",
        RefStatus::Missing => "missing",
        RefStatus::Unauthorized => "unauthorized",
    }
}
