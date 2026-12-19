use askama::Template;
use axum::extract::State;
use axum::response::Html;

use crate::state::AppState;

/// The admin `bin/db.sh` seeds, who owns the demo corpus. Offered as the
/// form's starting value; any other email signs in as a new, empty account.
const SEEDED_EMAIL: &str = "al@krondor.org";

#[derive(Template)]
#[template(path = "pages/dev_login.html")]
struct DevLoginTemplate {
    email: &'static str,
    /// Whether there are other providers to go back to.
    other_options: bool,
}

/// `GET /auth/dev/login` — the email form.
pub async fn handler(State(state): State<AppState>) -> Html<String> {
    let tmpl = DevLoginTemplate {
        email: SEEDED_EMAIL,
        other_options: state.auth.providers().len() > 1,
    };
    Html(tmpl.render().unwrap_or_default())
}
