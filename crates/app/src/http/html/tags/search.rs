use axum::extract::{Query, State};
use axum::response::{IntoResponse, Json};
use pack_core::database::models::TagDefinition;
use serde::{Deserialize, Serialize};

use crate::http::auth::RequireUser;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Serialize)]
pub struct TagHit {
    name: String,
    color: String,
    description: Option<String>,
}

/// Autocomplete over active tag definitions. Prefix matches rank above substring
/// matches; exact matches rank first. Case-insensitive. `limit` defaults to 10,
/// capped at 50.
pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> impl IntoResponse {
    let needle = query.q.trim().to_lowercase();
    let limit = query.limit.unwrap_or(10).min(50);

    let all = match TagDefinition::list(user.id(), &state.database).await {
        Ok(v) => v,
        Err(_) => return Json(Vec::<TagHit>::new()).into_response(),
    };

    let mut scored: Vec<(u8, String, TagDefinition)> = all
        .into_iter()
        .filter_map(|tag| {
            let name_lc = tag.name().to_lowercase();
            if needle.is_empty() {
                Some((3, name_lc, tag))
            } else if name_lc == needle {
                Some((0, name_lc, tag))
            } else if name_lc.starts_with(&needle) {
                Some((1, name_lc, tag))
            } else if name_lc.contains(&needle) {
                Some((2, name_lc, tag))
            } else {
                None
            }
        })
        .collect();

    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let hits: Vec<TagHit> = scored
        .into_iter()
        .take(limit)
        .map(|(_, _, tag)| TagHit {
            name: tag.name().to_string(),
            color: tag.color().to_string(),
            description: tag.description().map(|s| s.to_string()),
        })
        .collect();

    Json(hits).into_response()
}

/// Same scoring logic as `handler`, extracted for unit tests.
#[cfg(test)]
fn score(name: &str, needle: &str) -> Option<u8> {
    let name_lc = name.to_lowercase();
    if needle.is_empty() {
        Some(3)
    } else if name_lc == needle {
        Some(0)
    } else if name_lc.starts_with(needle) {
        Some(1)
    } else if name_lc.contains(needle) {
        Some(2)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_beats_prefix_beats_substring() {
        assert_eq!(score("rust", "rust"), Some(0));
        assert_eq!(score("rustacean", "rust"), Some(1));
        assert_eq!(score("crustacean", "rust"), Some(2));
        assert_eq!(score("unrelated", "rust"), None);
    }

    #[test]
    fn case_insensitive_on_name() {
        assert_eq!(score("RUST", "rust"), Some(0));
        assert_eq!(score("Rustacean", "rust"), Some(1));
    }

    #[test]
    fn empty_needle_matches_everything() {
        assert_eq!(score("anything", ""), Some(3));
    }
}
