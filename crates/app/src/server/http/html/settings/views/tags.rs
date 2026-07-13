use crate::fs::tags;
use crate::fs::tags::definition::TagDefinitionPatch;
use crate::fs::tags::{Tag, TagDefinition};
use askama::Template;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::Router;
use pack_api::tags::{COLOR_PRESETS, DEFAULT_COLOR};
use serde::Deserialize;
use uuid::Uuid;

use crate::server::http::auth::RequireUser;
use crate::server::http::html::{is_htmx_headers, wrap_bare};
use crate::state::AppState;

/// Sub-router mounted at `/settings/tags` by `settings::router()`.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_page).post(create))
        .route("/namespace/rename", post(rename_namespace))
        .route("/namespace/archive", post(archive_namespace))
        .route("/:id", post(update))
        .route("/:id/archive", post(archive))
        .route("/:id/unarchive", post(unarchive))
        .route("/:id/edit", get(edit_row))
        .route("/:id/row", get(show_row))
}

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

// --- Page: full list ---

#[derive(Template)]
#[template(path = "pages/settings/tags.html")]
struct TagsPageTemplate {
    active: Vec<TagDefinition>,
    archived: Vec<TagDefinition>,
    namespaces: Vec<String>,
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

    let namespaces = TagDefinition::namespaces(user_id, &state.database)
        .await
        .unwrap_or_default();

    let tmpl = TagsPageTemplate {
        active,
        archived,
        namespaces,
        color_choices: color_choices(DEFAULT_COLOR),
        error,
    };
    let html = tmpl.render().unwrap_or_default();
    if is_htmx_headers(headers) {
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
    let (name, color, description) = normalise_input(form.name, form.color, form.description);
    let name = match name {
        Ok(t) => t,
        Err(e) => return render_list_page(&state, user.id(), Some(e), &headers).await,
    };

    // A `namespace:value` name files the tag under that namespace (the prefix
    // *is* the namespace — nothing to materialize). Shape is enforced by
    // `tags::parse` inside `normalise_input` above.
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
    let (name, color, description) = normalise_input(form.name, form.color, form.description);
    let name = match name {
        Ok(t) => t,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };

    let tag = match TagDefinition::find_by_id(id, user.id(), &state.database).await {
        Ok(Some(t)) => t,
        Ok(None) => return (StatusCode::NOT_FOUND, "tag not found").into_response(),
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("failed to load tag: {e}"),
            )
                .into_response()
        }
    };

    let patch = TagDefinitionPatch {
        name: Some(name),
        color: Some(color),
        description: Some(description),
    };
    match tag.patch(patch, &state.database).await {
        Ok(tag) => Html(render_tag_row(&tag)).into_response(),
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

// --- Action: namespace rename / delete ---

#[derive(Deserialize)]
struct RenameNsForm {
    old: String,
    new: String,
}

async fn rename_namespace(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<RenameNsForm>,
) -> impl IntoResponse {
    let old = form.old.trim();
    let new = form.new.trim();
    if new.is_empty() || new.contains(':') || new.chars().any(char::is_whitespace) {
        return render_list_page(
            &state,
            user.id(),
            Some("Namespace must be a single word with no ':' or spaces.".into()),
            &headers,
        )
        .await;
    }
    match TagDefinition::rename_namespace(user.id(), old, new, &state.database).await {
        Ok(()) => render_list_page(&state, user.id(), None, &headers).await,
        Err(e) => {
            let msg = if e
                .as_database_error()
                .is_some_and(|d| d.is_unique_violation())
            {
                format!("renaming would collide with an existing tag in '{new}'")
            } else {
                format!("rename failed: {e}")
            };
            render_list_page(&state, user.id(), Some(msg), &headers).await
        }
    }
}

#[derive(Deserialize)]
struct ArchiveNsForm {
    name: String,
}

async fn archive_namespace(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ArchiveNsForm>,
) -> impl IntoResponse {
    if let Err(e) =
        TagDefinition::archive_namespace(user.id(), form.name.trim(), &state.database).await
    {
        tracing::warn!(error = %e, "tags: namespace archive failed");
    }
    render_list_page(&state, user.id(), None, &headers).await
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
) -> (Result<Tag, String>, String, Option<String>) {
    let color = normalise_color(&color);
    let description = description.and_then(|d| {
        let t = d.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    });

    let name = tags::parse(name.trim()).map_err(|e| format!("invalid tag name: {e}"));

    (name, color, description)
}

fn normalise_color(input: &str) -> String {
    let trimmed = input.trim();
    if pack_api::tags::is_hex_color(trimmed) {
        trimmed.to_string()
    } else {
        DEFAULT_COLOR.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_normalisation_falls_back_to_default() {
        assert_eq!(normalise_color("#ef4444"), "#ef4444");
        assert_eq!(normalise_color("red"), DEFAULT_COLOR);
        assert_eq!(normalise_color(""), DEFAULT_COLOR);
    }

    #[test]
    fn input_normalisation_trims_and_validates() {
        let (name, _, desc) =
            normalise_input("  hello ".into(), "#ef4444".into(), Some("  ".into()));
        assert_eq!(name.unwrap().as_str(), "hello");
        assert!(desc.is_none());
    }

    #[test]
    fn input_normalisation_rejects_whitespace_in_tag() {
        let (name, _, _) = normalise_input("bad tag".into(), "#ef4444".into(), None);
        assert!(name.is_err());
    }
}
