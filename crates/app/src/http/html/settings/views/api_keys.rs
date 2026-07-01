use askama::Template;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use pack_core::database::models::{ApiKey, Profile};
use serde::Deserialize;
use uuid::Uuid;

use crate::http::auth::RequireUser;
use crate::http::html::wrap_bare;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_page).post(create))
        .route("/:id/revoke", post(revoke))
}

#[derive(Template)]
#[template(path = "pages/settings/api_keys.html")]
struct ApiKeysPageTemplate {
    keys: Vec<ApiKey>,
    profiles: Vec<Profile>,
    new_token: Option<NewTokenView>,
    error: Option<String>,
}

struct NewTokenView {
    name: String,
    raw: String,
}

fn is_htmx(headers: &HeaderMap) -> bool {
    headers.contains_key("HX-Request")
}

async fn list_page(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    render_page(&state, user.id(), None, None, &headers).await
}

#[derive(Deserialize)]
struct CreateForm {
    name: String,
    /// Profile id to attach (its tags are write-stamped). Empty = none.
    #[serde(default)]
    profile_id: String,
}

async fn create(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CreateForm>,
) -> Response {
    let name = form.name.trim().to_string();
    if name.is_empty() {
        return render_page(
            &state,
            user.id(),
            None,
            Some("Name is required.".into()),
            &headers,
        )
        .await;
    }
    if name.len() > 64 {
        return render_page(
            &state,
            user.id(),
            None,
            Some("Name must be 64 characters or fewer.".into()),
            &headers,
        )
        .await;
    }

    // Attach the selected profile (empty/invalid → none). mint validates
    // ownership.
    let profile_id = {
        let t = form.profile_id.trim();
        if t.is_empty() {
            None
        } else {
            Uuid::parse_str(t).ok()
        }
    };

    match ApiKey::mint(&state.database, user.id(), &name, profile_id).await {
        Ok((_, raw)) => {
            let new_token = Some(NewTokenView { name, raw });
            render_page(&state, user.id(), new_token, None, &headers).await
        }
        Err(e) => {
            tracing::warn!(error = %e, "api_key mint failed");
            render_page(
                &state,
                user.id(),
                None,
                Some(format!("Failed to create key: {e}")),
                &headers,
            )
            .await
        }
    }
}

async fn revoke(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = ApiKey::revoke(&state.database, id, user.id()).await {
        tracing::warn!(error = %e, "api_key revoke failed");
        return render_page(
            &state,
            user.id(),
            None,
            Some(format!("Failed to revoke key: {e}")),
            &headers,
        )
        .await;
    }
    render_page(&state, user.id(), None, None, &headers).await
}

async fn render_page(
    state: &AppState,
    user_id: Uuid,
    new_token: Option<NewTokenView>,
    error: Option<String>,
    headers: &HeaderMap,
) -> Response {
    let keys = match ApiKey::list_for_user(&state.database, user_id).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "api_keys: failed to list");
            return (StatusCode::INTERNAL_SERVER_ERROR, "failed to load api keys").into_response();
        }
    };
    let profiles = Profile::list(user_id, &state.database)
        .await
        .unwrap_or_default();

    let tmpl = ApiKeysPageTemplate {
        keys,
        profiles,
        new_token,
        error,
    };
    let html = tmpl.render().unwrap_or_default();
    if is_htmx(headers) {
        Html(html).into_response()
    } else {
        Html(wrap_bare("API Keys — Settings", html)).into_response()
    }
}
