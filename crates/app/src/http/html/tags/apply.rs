use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json};
use pack_core::database::models::FsNode;
use uuid::Uuid;

use crate::http::auth::RequireUser;
use crate::state::AppState;

/// `GET /tags/for/:node_id` — current (own) tags on a document or folder.
pub async fn get_for(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(node_id): Path<Uuid>,
) -> impl IntoResponse {
    match FsNode::node_by_id(&state.database, node_id).await {
        Ok(Some(node)) if node.user_id() == user.id() => Json(node.tags().to_vec()).into_response(),
        _ => (StatusCode::NOT_FOUND, "node not found").into_response(),
    }
}

/// `POST /tags/for/:node_id` — replace the tag set on a document.
///
/// Accepts `application/x-www-form-urlencoded` with either shape:
/// - repeated `tags=<name>` keys (what the chip input sends), or
/// - a single `tags_csv=<a,b,c>` field (fallback for callers that can't repeat keys).
///
/// We parse the body manually because `axum::Form` rejects repeated keys into a Vec.
pub async fn apply(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(node_id): Path<Uuid>,
    body: Bytes,
) -> impl IntoResponse {
    match FsNode::node_by_id(&state.database, node_id).await {
        Ok(Some(n)) if n.user_id() == user.id() => {}
        _ => return (StatusCode::NOT_FOUND, "node not found").into_response(),
    }

    let names = parse_tag_names(&body);

    match FsNode::set_tags(&state.database, node_id, &names, user.id()).await {
        Ok(node) => Json(node.tags().to_vec()).into_response(),
        Err(e) => {
            let msg = format!("{e}");
            (StatusCode::BAD_REQUEST, msg).into_response()
        }
    }
}

fn parse_tag_names(body: &[u8]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (k, v) in url::form_urlencoded::parse(body) {
        match k.as_ref() {
            "tags" => {
                let t = v.trim();
                if !t.is_empty() {
                    names.push(t.to_string());
                }
            }
            "tags_csv" => {
                for s in v.split(',') {
                    let t = s.trim();
                    if !t.is_empty() {
                        names.push(t.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_repeated_key() {
        assert_eq!(parse_tag_names(b"tags=rust"), vec!["rust".to_string()]);
    }

    #[test]
    fn multiple_repeated_keys_dedup_and_sort() {
        let got = parse_tag_names(b"tags=rust&tags=python&tags=rust");
        assert_eq!(got, vec!["python".to_string(), "rust".to_string()]);
    }

    #[test]
    fn csv_fallback() {
        let got = parse_tag_names(b"tags_csv=rust%2C%20python%20%2C%20go");
        assert_eq!(
            got,
            vec!["go".to_string(), "python".to_string(), "rust".to_string()]
        );
    }

    #[test]
    fn empty_body_yields_empty_set() {
        assert!(parse_tag_names(b"").is_empty());
    }

    #[test]
    fn mixed_repeated_and_csv() {
        let got = parse_tag_names(b"tags=rust&tags_csv=python,go");
        assert_eq!(
            got,
            vec!["go".to_string(), "python".to_string(), "rust".to_string()]
        );
    }
}
