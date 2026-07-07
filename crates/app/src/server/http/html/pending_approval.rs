use askama::Template;
use axum::response::Html;

use crate::server::http::auth::OptionalUser;

#[derive(Template)]
#[template(path = "pages/pending_approval.html")]
struct PendingApprovalTemplate {
    email: Option<String>,
}

pub async fn handler(OptionalUser(user): OptionalUser) -> Html<String> {
    let tmpl = PendingApprovalTemplate {
        email: user.map(|u| u.email().to_string()),
    };
    Html(tmpl.render().unwrap_or_default())
}
