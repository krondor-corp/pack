//! The ⌘K palette backend: parses the filter grammar and previews it.
//!
//! Grammar: whitespace-separated tokens; `#name` tokens are tag filters
//! (matched case-insensitively against the registry), everything else is
//! free text for the hybrid search. A trailing `#partial` (no space after)
//! is a tag being typed — it drives completions, not the filter.
//!
//! The palette itself is a *preview/composer*: the response carries a
//! `filter` descriptor (the `/files?tags=…&q=…` URL that makes the search
//! persistent as a view filter) plus transient document hits for jumping
//! straight to a result.

use std::collections::HashSet;

use crate::fs::tags::TagDefinition;
use axum::extract::{Query, State};
use axum::response::Json;
use serde::{Deserialize, Serialize};

use crate::fs::search::search_chunks;
use crate::fs::FsNode;
use crate::server::http::auth::RequireUser;
use crate::state::AppState;

const SNIPPET_MAX: usize = 160;
const DOC_LIMIT: usize = 8;
const TAG_LIMIT: usize = 8;
/// Over-fetch when tag-filtering search hits, then whittle down.
const TAG_FILTER_OVERFETCH: u32 = 50;

#[derive(Deserialize)]
pub struct PaletteParams {
    #[serde(default)]
    q: String,
}

#[derive(Serialize)]
pub struct PaletteResponse {
    /// The committed filter this input composes, if any — `url` applies it
    /// to the files view; `q`/`tags` echo what it means.
    filter: Option<FilterDescriptor>,
    documents: Vec<DocumentHit>,
    /// Completions for a trailing `#partial` token.
    tags: Vec<TagHit>,
}

#[derive(Serialize)]
struct FilterDescriptor {
    url: String,
    q: String,
    tags: Vec<TagChip>,
}

#[derive(Serialize)]
struct TagChip {
    name: String,
    color: String,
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
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Query(params): Query<PaletteParams>,
) -> Json<PaletteResponse> {
    let raw = params.q.as_str();
    if raw.trim().is_empty() {
        return Json(PaletteResponse {
            filter: None,
            documents: Vec::new(),
            tags: Vec::new(),
        });
    }

    // ── parse the grammar ────────────────────────────────────────────
    let trailing_partial: Option<String> = if raw.ends_with(char::is_whitespace) {
        None
    } else {
        raw.split_whitespace()
            .last()
            .filter(|t| t.starts_with('#'))
            .map(|t| t[1..].to_lowercase())
    };

    let mut tag_tokens: Vec<String> = Vec::new();
    let mut text_tokens: Vec<&str> = Vec::new();
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    let last_idx = tokens.len().saturating_sub(1);
    for (i, tok) in tokens.iter().enumerate() {
        if let Some(name) = tok.strip_prefix('#') {
            // The trailing partial is "being typed" — completions, not filter.
            if i == last_idx && trailing_partial.is_some() {
                continue;
            }
            if !name.is_empty() {
                tag_tokens.push(name.to_lowercase());
            }
        } else {
            text_tokens.push(tok);
        }
    }
    let text = text_tokens.join(" ");

    // ── resolve tags against the registry ────────────────────────────
    let registry = TagDefinition::list(user.id(), &state.database)
        .await
        .unwrap_or_default();
    let canonical: Vec<TagChip> = tag_tokens
        .iter()
        .filter_map(|t| {
            registry
                .iter()
                .find(|d| d.name().as_str().to_lowercase() == *t)
                .map(|d| TagChip {
                    name: d.name().to_string(),
                    color: d.color().to_string(),
                })
        })
        .collect();
    let tag_names: Vec<String> = canonical.iter().map(|c| c.name.clone()).collect();

    // ── completions for the trailing partial ─────────────────────────
    let tags: Vec<TagHit> = match &trailing_partial {
        Some(partial) => registry
            .iter()
            .filter(|d| d.name().as_str().to_lowercase().contains(partial.as_str()))
            .filter(|d| !tag_names.contains(&d.name().to_string()))
            .take(TAG_LIMIT)
            .map(|d| TagHit {
                name: d.name().to_string(),
                color: d.color().to_string(),
            })
            .collect(),
        None => Vec::new(),
    };

    // ── preview hits honoring the composed filter ─────────────────────
    let allowed_paths: Option<HashSet<String>> = if tag_names.is_empty() {
        None
    } else {
        FsNode::list_paths(&state.database, user.id(), &tag_names, false)
            .await
            .map(|rows| {
                rows.into_iter()
                    .filter(|(_, is_folder)| !is_folder)
                    .map(|(p, _)| p.as_str().to_string())
                    .collect()
            })
            .ok()
    };

    let documents: Vec<DocumentHit> = if !text.is_empty() {
        let fetch = if allowed_paths.is_some() {
            TAG_FILTER_OVERFETCH
        } else {
            DOC_LIMIT as u32
        };
        match search_chunks(&state.database, &state.ai, &text, Some(fetch), user.id()).await {
            Ok(hits) => hits
                .into_iter()
                .filter(|h| {
                    allowed_paths
                        .as_ref()
                        .is_none_or(|allowed| allowed.contains(&h.path))
                })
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
    } else if let Some(allowed) = &allowed_paths {
        // Tag-only filter: preview the documents carrying the tags.
        let mut paths: Vec<&String> = allowed.iter().collect();
        paths.sort();
        paths
            .into_iter()
            .take(DOC_LIMIT)
            .map(|p| DocumentHit {
                url: format!("/files/{}", p.trim_start_matches('/')),
                path: p.clone(),
                heading: String::new(),
                snippet: String::new(),
            })
            .collect()
    } else {
        Vec::new()
    };

    // ── the committed filter this input represents ────────────────────
    let filter = if text.is_empty() && tag_names.is_empty() {
        None
    } else {
        let csv = tag_names.join(",");
        Some(FilterDescriptor {
            url: format!("/files{}", filter_query_string(&csv, &text)),
            q: text.clone(),
            tags: canonical,
        })
    };

    Json(PaletteResponse {
        filter,
        documents,
        tags,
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

/// Percent-encode a query-string value (RFC 3986 unreserved set kept).
fn urlencode(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            _ => {
                let mut buf = [0u8; 4];
                let bytes = c.encode_utf8(&mut buf).as_bytes();
                bytes.iter().map(|b| format!("%{b:02X}")).collect()
            }
        })
        .collect()
}

/// The `?tags=…&q=…` suffix that makes a search a tree filter. Empty filter →
/// empty string.
fn filter_query_string(tags_csv: &str, q: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !tags_csv.is_empty() {
        parts.push(format!("tags={}", urlencode(tags_csv)));
    }
    if !q.is_empty() {
        parts.push(format!("q={}", urlencode(q)));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}
