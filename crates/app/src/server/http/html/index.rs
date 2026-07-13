use askama::Template;
use axum::extract::State;
use axum::response::Html;

use crate::server::http::auth::OptionalUser;
use crate::state::AppState;

#[derive(Template)]
#[template(path = "pages/index.html")]
struct IndexTemplate {
    user_name: Option<String>,
    wiki_url: Option<String>,
}

pub async fn handler(
    OptionalUser(user): OptionalUser,
    State(state): State<AppState>,
) -> Html<String> {
    let tmpl = IndexTemplate {
        user_name: user.map(|u| u.name().to_string()),
        wiki_url: state.wiki_url.clone(),
    };
    Html(tmpl.render().unwrap_or_default())
}
