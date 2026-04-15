use askama::Template;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::Router;
use pack_core::database::models::TagDefinition;
use pack_core::tags;
use serde::Deserialize;
use uuid::Uuid;

use crate::http::auth::RequireUser;
use crate::http::html::wrap_bare;
use crate::state::AppState;

/// Sub-router mounted at `/settings/tags` by `settings::router()`.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_page).post(create))
        .route("/:id", post(update))
        .route("/:id/archive", post(archive))
        .route("/:id/unarchive", post(unarchive))
        .route("/:id/edit", get(edit_row))
        .route("/:id/row", get(show_row))
}

const COLOR_PRESETS: &[&str] = &[
    "#ef4444", // red
    "#f59e0b", // amber
    "#10b981", // emerald
    "#3b82f6", // blue
    "#8b5cf6", // violet
    "#ec4899", // pink
    "#64748b", // slate
    "#14b8a6", // teal
];

const DEFAULT_COLOR: &str = "#64748b";

struct ColorChoice {
    value: &'static str,
    selected: bool,
}

fn color_choices(selected: &str) -> Vec<ColorChoice> {
    COLOR_PRESETS
        .iter()
        .map(|&c| ColorChoice {
            value: c,
            selected: c == selected,
        })
        .collect()
}

fn is_htmx(headers: &HeaderMap) -> bool {
    headers.contains_key("HX-Request")
}

// --- Page: full list ---

#[derive(Template)]
#[template(path = "pages/settings/tags.html")]
struct TagsPageTemplate {
    active: Vec<TagDefinition>,
    archived: Vec<TagDefinition>,
    color_choices: Vec<ColorChoice>,
    error: Option<String>,
}

async fn list_page(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    render_list_page(&state, user.id(), None, &headers).await
}

async fn render_list_page(
    state: &AppState,
    user_id: Uuid,
    error: Option<String>,
    headers: &HeaderMap,
) -> axum::response::Response {
    let all = match TagDefinition::list_including_archived(user_id, &state.database).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "tags: failed to list");
            return (StatusCode::INTERNAL_SERVER_ERROR, "failed to load tags").into_response();
        }
    };
    let (active, archived): (Vec<_>, Vec<_>) = all.into_iter().partition(|t| !t.is_archived());

    let tmpl = TagsPageTemplate {
        active,
        archived,
        color_choices: color_choices(DEFAULT_COLOR),
        error,
    };
    let html = tmpl.render().unwrap_or_default();
    if is_htmx(headers) {
        Html(html).into_response()
    } else {
        Html(wrap_bare("Tags — Settings", html)).into_response()
    }
}

// --- Action: create ---

#[derive(Deserialize)]
struct CreateForm {
    name: String,
    color: String,
    description: Option<String>,
}

async fn create(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CreateForm>,
) -> impl IntoResponse {
    let (name, color, description, err) = normalise_input(form.name, form.color, form.description);

    if let Some(e) = err {
        return render_list_page(&state, user.id(), Some(e), &headers).await;
    }

    match TagDefinition::create(
        &name,
        &color,
        description.as_deref(),
        user.id(),
        &state.database,
    )
    .await
    {
        Ok(_) => render_list_page(&state, user.id(), None, &headers).await,
        Err(e) => {
            let msg = if let Some(db_err) = e.as_database_error() {
                if db_err.is_unique_violation() {
                    format!("tag \"{name}\" already exists")
                } else {
                    format!("failed to create tag: {e}")
                }
            } else {
                format!("failed to create tag: {e}")
            };
            render_list_page(&state, user.id(), Some(msg), &headers).await
        }
    }
}

// --- Action: update (save edits from edit_row) ---

#[derive(Deserialize)]
struct UpdateForm {
    name: String,
    color: String,
    description: Option<String>,
}

async fn update(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Form(form): Form<UpdateForm>,
) -> impl IntoResponse {
    let (name, color, description, err) = normalise_input(form.name, form.color, form.description);

    if let Some(e) = err {
        return (StatusCode::BAD_REQUEST, e).into_response();
    }

    match TagDefinition::update(
        id,
        &name,
        &color,
        description.as_deref(),
        user.id(),
        &state.database,
    )
    .await
    {
        Ok(Some(tag)) => Html(render_tag_row(&tag)).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "tag not found").into_response(),
        Err(e) => {
            let status = if e
                .as_database_error()
                .is_some_and(|d| d.is_unique_violation())
            {
                StatusCode::CONFLICT
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            (status, format!("failed to update tag: {e}")).into_response()
        }
    }
}

// --- Action: archive / unarchive ---

async fn archive(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> impl IntoResponse {
    match TagDefinition::archive(id, user.id(), &state.database).await {
        Ok(Some(_)) => render_list_page(&state, user.id(), None, &headers).await,
        Ok(None) => (StatusCode::NOT_FOUND, "tag not found").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "failed to archive").into_response(),
    }
}

async fn unarchive(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> impl IntoResponse {
    match TagDefinition::unarchive(id, user.id(), &state.database).await {
        Ok(Some(_)) => render_list_page(&state, user.id(), None, &headers).await,
        Ok(None) => (StatusCode::NOT_FOUND, "tag not found").into_response(),
        Err(_) => {
            render_list_page(
                &state,
                user.id(),
                Some(
                    "Could not unarchive — another active tag already holds this name. Rename or \
                     archive the other first."
                        .to_string(),
                ),
                &headers,
            )
            .await
        }
    }
}

// --- Row-level htmx helpers ---

#[derive(Template)]
#[template(path = "partials/tag_row.html")]
struct TagRowTemplate<'a> {
    tag: &'a TagDefinition,
}

#[derive(Template)]
#[template(path = "partials/tag_row_edit.html")]
struct TagRowEditTemplate<'a> {
    tag: &'a TagDefinition,
    color_choices: Vec<ColorChoice>,
}

fn render_tag_row(tag: &TagDefinition) -> String {
    TagRowTemplate { tag }.render().unwrap_or_default()
}

async fn show_row(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    match TagDefinition::find_by_id(id, user.id(), &state.database).await {
        Ok(Some(tag)) => Html(render_tag_row(&tag)).into_response(),
        _ => (StatusCode::NOT_FOUND, "tag not found").into_response(),
    }
}

async fn edit_row(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    match TagDefinition::find_by_id(id, user.id(), &state.database).await {
        Ok(Some(tag)) => Html(
            TagRowEditTemplate {
                tag: &tag,
                color_choices: color_choices(tag.color()),
            }
            .render()
            .unwrap_or_default(),
        )
        .into_response(),
        _ => (StatusCode::NOT_FOUND, "tag not found").into_response(),
    }
}

// --- Input normalisation + validation ---

fn normalise_input(
    name: String,
    color: String,
    description: Option<String>,
) -> (String, String, Option<String>, Option<String>) {
    let name = name.trim().to_string();
    let color = normalise_color(&color);
    let description = description.and_then(|d| {
        let t = d.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    });

    let err = if let Err(e) = tags::parse(&name) {
        Some(format!("invalid tag name: {e}"))
    } else {
        None
    };

    (name, color, description, err)
}

fn normalise_color(input: &str) -> String {
    let trimmed = input.trim();
    if is_valid_hex(trimmed) {
        trimmed.to_string()
    } else {
        DEFAULT_COLOR.to_string()
    }
}

fn is_valid_hex(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' {
        return false;
    }
    bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_validation() {
        assert!(is_valid_hex("#ef4444"));
        assert!(is_valid_hex("#EF4444"));
        assert!(!is_valid_hex("ef4444"));
        assert!(!is_valid_hex("#ef44"));
        assert!(!is_valid_hex("#ef4444aa"));
        assert!(!is_valid_hex("#xyz123"));
    }

    #[test]
    fn color_normalisation_falls_back_to_default() {
        assert_eq!(normalise_color("#ef4444"), "#ef4444");
        assert_eq!(normalise_color("red"), DEFAULT_COLOR);
        assert_eq!(normalise_color(""), DEFAULT_COLOR);
    }

    #[test]
    fn input_normalisation_trims_and_validates() {
        let (name, _, desc, err) =
            normalise_input("  hello ".into(), "#ef4444".into(), Some("  ".into()));
        assert_eq!(name, "hello");
        assert!(desc.is_none());
        assert!(err.is_none());
    }

    #[test]
    fn input_normalisation_rejects_whitespace_in_tag() {
        let (_, _, _, err) = normalise_input("bad tag".into(), "#ef4444".into(), None);
        assert!(err.is_some());
    }
}
