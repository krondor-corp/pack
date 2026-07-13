use axum::extract::State;
use axum::response::Redirect;

use crate::server::http::auth::OptionalUser;
use crate::state::AppState;

/// The app is login-first — the public front page lives on the web service
/// (root domain). Signed-in users land in their files; everyone else at the
/// login page.
pub async fn handler(OptionalUser(user): OptionalUser, State(_): State<AppState>) -> Redirect {
    if user.is_some() {
        Redirect::to("/files")
    } else {
        Redirect::to("/login")
    }
}
