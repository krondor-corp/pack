use askama::Template;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use axum_extra::extract::Form;
use pack_core::database::models::{Profile, TagDefinition};
use serde::Deserialize;
use uuid::Uuid;

use crate::http::auth::RequireUser;
use crate::http::html::wrap_bare;
use crate::state::AppState;

/// Sub-router mounted at `/settings/profiles`.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_page).post(create))
        .route("/:id/tags", post(set_tags))
        .route("/:id/archive", post(archive))
}

fn is_htmx(headers: &HeaderMap) -> bool {
    headers.contains_key("HX-Request")
}

#[derive(Template)]
#[template(path = "pages/settings/profiles.html")]
struct ProfilesPageTemplate {
    profiles: Vec<Profile>,
    namespaces: Vec<String>,
    tags: Vec<TagDefinition>,
    error: Option<String>,
}

async fn list_page(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    render(&state, user.id(), None, &headers).await
}

async fn render(
    state: &AppState,
    user_id: Uuid,
    error: Option<String>,
    headers: &HeaderMap,
) -> Response {
    let db = &state.database;
    let (profiles, namespaces, tags) = match (
        Profile::list(user_id, db).await,
        TagDefinition::namespaces(user_id, db).await,
        TagDefinition::list(user_id, db).await,
    ) {
        (Ok(p), Ok(n), Ok(t)) => (p, n, t),
        _ => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "failed to load profiles").into_response();
        }
    };
    let html = ProfilesPageTemplate {
        profiles,
        namespaces,
        tags,
        error,
    }
    .render()
    .unwrap_or_default();
    if is_htmx(headers) {
        Html(html).into_response()
    } else {
        Html(wrap_bare("Profiles — Settings", html)).into_response()
    }
}

#[derive(Deserialize)]
struct CreateForm {
    name: String,
    #[serde(default)]
    description: String,
    /// Repeated `tag_ids` checkbox values (axum_extra::Form supports Vec).
    #[serde(default)]
    tag_ids: Vec<Uuid>,
}

async fn create(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CreateForm>,
) -> impl IntoResponse {
    let name = form.name.trim().to_string();
    if name.is_empty() {
        return render(
            &state,
            user.id(),
            Some("Name is required.".into()),
            &headers,
        )
        .await;
    }
    let description = {
        let t = form.description.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.to_string())
        }
    };

    let profile =
        match Profile::create(user.id(), &name, description.as_deref(), &state.database).await {
            Ok(p) => p,
            Err(e) => {
                let msg = if e
                    .as_database_error()
                    .is_some_and(|d| d.is_unique_violation())
                {
                    format!("profile \"{name}\" already exists")
                } else {
                    format!("failed to create profile: {e}")
                };
                return render(&state, user.id(), Some(msg), &headers).await;
            }
        };

    if let Err(e) = Profile::set_tags(profile.id(), &form.tag_ids, user.id(), &state.database).await
    {
        tracing::warn!(error = %e, "profiles: set_tags on create failed");
    }

    render(&state, user.id(), None, &headers).await
}

#[derive(Deserialize)]
struct SetTagsForm {
    #[serde(default)]
    tag_ids: Vec<Uuid>,
}

async fn set_tags(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Form(form): Form<SetTagsForm>,
) -> impl IntoResponse {
    if let Err(e) = Profile::set_tags(id, &form.tag_ids, user.id(), &state.database).await {
        tracing::warn!(error = %e, "profiles: set_tags failed");
    }
    render(&state, user.id(), None, &headers).await
}

async fn archive(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(e) = Profile::archive(id, user.id(), &state.database).await {
        tracing::warn!(error = %e, "profiles: archive failed");
    }
    render(&state, user.id(), None, &headers).await
}
