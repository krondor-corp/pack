use axum::extract::{Query, State};
use axum::response::Json;
use pack_core::database::models::{ChatThread, TagDefinition};
use serde::{Deserialize, Serialize};

use crate::ai::search_documents;
use crate::http::auth::RequireUser;
use crate::state::AppState;

const SNIPPET_MAX: usize = 160;
const DOC_LIMIT: usize = 8;
const TAG_LIMIT: usize = 8;
const CHAT_LIMIT: usize = 8;

#[derive(Deserialize)]
pub struct PaletteParams {
    #[serde(default)]
    q: String,
}

#[derive(Serialize)]
pub struct PaletteResponse {
    documents: Vec<DocumentHit>,
    tags: Vec<TagHit>,
    chats: Vec<ChatHit>,
}

#[derive(Serialize)]
struct DocumentHit {
    path: String,
    heading: String,
    snippet: String,
    url: String,
}

#[derive(Serialize)]
struct TagHit {
    name: String,
    color: String,
    url: String,
}

#[derive(Serialize)]
struct ChatHit {
    id: String,
    title: String,
    url: String,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Query(params): Query<PaletteParams>,
) -> Json<PaletteResponse> {
    let raw = params.q.trim();
    let (prefix, query) = match raw.chars().next() {
        Some('#') => (Some('#'), raw[1..].trim()),
        Some('/') => (Some('/'), raw[1..].trim()),
        Some('@') => (Some('@'), raw[1..].trim()),
        _ => (None, raw),
    };

    if query.is_empty() {
        return Json(PaletteResponse {
            documents: Vec::new(),
            tags: Vec::new(),
            chats: Vec::new(),
        });
    }

    let needle = query.to_lowercase();

    let documents = if matches!(prefix, None | Some('/')) {
        match search_documents(
            &state.database,
            &state.ai,
            query,
            Some(DOC_LIMIT as u32),
            user.id(),
        )
        .await
        {
            Ok(hits) => hits
                .into_iter()
                .take(DOC_LIMIT)
                .map(|h| DocumentHit {
                    url: format!("/files/{}", h.path.trim_start_matches('/')),
                    path: h.path.clone(),
                    heading: h.heading_path.join(" › "),
                    snippet: truncate(&h.content, SNIPPET_MAX),
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    } else {
        Vec::new()
    };

    let tags = if matches!(prefix, None | Some('#')) {
        TagDefinition::list(user.id(), &state.database)
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.name().to_lowercase().contains(&needle))
            .take(TAG_LIMIT)
            .map(|t| TagHit {
                url: format!("/search?tags={}", urlencoding_simple(t.name())),
                name: t.name().to_string(),
                color: t.color().to_string(),
            })
            .collect()
    } else {
        Vec::new()
    };

    let chats = if matches!(prefix, None | Some('@')) {
        ChatThread::list_for_user(user.id(), &state.database)
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.title().to_lowercase().contains(&needle))
            .take(CHAT_LIMIT)
            .map(|t| ChatHit {
                url: format!("/chat/{}", t.id()),
                id: t.id().to_string(),
                title: t.title().to_string(),
            })
            .collect()
    } else {
        Vec::new()
    };

    Json(PaletteResponse {
        documents,
        tags,
        chats,
    })
}

fn truncate(text: &str, max: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max {
        return collapsed;
    }
    let cut: String = collapsed.chars().take(max).collect();
    format!("{cut}…")
}

fn urlencoding_simple(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            ' ' => "%20".to_string(),
            _ => {
                let mut buf = [0u8; 4];
                let bytes = c.encode_utf8(&mut buf).as_bytes();
                bytes.iter().map(|b| format!("%{b:02X}")).collect()
            }
        })
        .collect()
}
