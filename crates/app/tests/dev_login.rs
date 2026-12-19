//! The dev-trust login, end to end. Only built with `--features dev-login`,
//! and `#[ignore]`d like the other server tests because it needs
//! `DATABASE_URL`:
//!
//! ```text
//! DATABASE_URL=postgres://... cargo test -p pack-app --features dev-login \
//!     --test dev_login -- --ignored
//! ```
#![cfg(feature = "dev-login")]

use std::net::SocketAddr;

use serde_json::{json, Value};

use pack_app::config::Config;
use pack_app::server;
use pack_app::state::AppState;

const EMAIL: &str = "dev-login-itest@example.com";

async fn spawn_app() -> SocketAddr {
    // dev-trust alone: no Google credentials anywhere.
    std::env::set_var("PACK_AUTH", "dev-trust");
    std::env::set_var("HOST_NAME", "http://127.0.0.1:1");
    std::env::set_var("SERVICE_SECRET", "dev-secret-change-in-prod");
    std::env::set_var("VOYAGE_API_KEY", "test-voyage-key");
    std::env::remove_var("GOOGLE_O_AUTH_CLIENT_ID");
    std::env::remove_var("GOOGLE_O_AUTH_CLIENT_SECRET");

    let config = Config::from_env().expect("config without Google credentials");
    let state = AppState::from_config(&config).await.expect("app state");
    sqlx::query("DELETE FROM users WHERE email = $1")
        .bind(EMAIL)
        .execute(&*state.database)
        .await
        .expect("clear test user");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("local_addr");
    let app = server::build_router(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

#[tokio::test]
#[ignore]
async fn typing_an_email_signs_in_as_an_approved_admin() {
    let addr = spawn_app().await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("client");

    // No session: the only provider is dev-trust, so that is where you go.
    let resp = client
        .get(format!("{base}/files"))
        .send()
        .await
        .expect("files");
    assert!(resp.status().is_redirection());
    assert_eq!(resp.headers()["location"], "/auth/dev/login");

    // Google is off: its routes do not exist.
    let resp = client
        .get(format!("{base}/auth/google/login"))
        .send()
        .await
        .expect("google");
    assert_eq!(resp.status(), 404);

    // The form names the route it posts to.
    let form = client
        .get(format!("{base}/auth/dev/login"))
        .send()
        .await
        .expect("form");
    assert_eq!(form.status(), 200);
    assert!(form
        .text()
        .await
        .expect("html")
        .contains("Development only"));

    // Not an email: refused, no session.
    let resp = client
        .post(format!("{base}/auth/dev/login"))
        .form(&[("email", "not an email")])
        .send()
        .await
        .expect("bad email");
    assert_eq!(resp.status(), 400);
    assert!(resp.headers().get("set-cookie").is_none());

    // An email: a session cookie and a redirect into the app.
    let resp = client
        .post(format!("{base}/auth/dev/login"))
        .form(&[("email", EMAIL)])
        .send()
        .await
        .expect("sign in");
    assert!(resp.status().is_redirection());
    assert_eq!(resp.headers()["location"], "/files");
    let cookie = resp.headers()["set-cookie"].to_str().expect("cookie");
    let session = cookie.split(';').next().expect("session pair").to_string();
    assert!(session.starts_with("session="));

    // The session works, and the new account is an admin who needs no
    // approval.
    let whoami: Value = client
        .post(format!("{base}/rpc"))
        .header("cookie", &session)
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"whoami","params":{}}))
        .send()
        .await
        .expect("whoami")
        .json()
        .await
        .expect("json");
    assert_eq!(whoami["result"]["email"], EMAIL, "{whoami}");
    assert_eq!(whoami["result"]["is_admin"], true, "{whoami}");
}
