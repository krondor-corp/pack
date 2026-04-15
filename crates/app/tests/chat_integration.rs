//! Integration tests for the chat Phase 0 flow (create thread → post message → reload).
//!
//! These tests spawn the full Axum app against a real Postgres DB and hit it
//! with `reqwest`. They're `#[ignore]` by default because they require:
//!
//!   - `DATABASE_URL` — Postgres connection string
//!   - (optional) `SERVICE_SECRET` — defaults to `dev-secret-change-in-prod`
//!
//! Run with:
//!
//! ```text
//! DATABASE_URL=postgres://... cargo test --test chat_integration -- --ignored
//! ```

use std::net::SocketAddr;

use jsonwebtoken::{encode, EncodingKey, Header};
use reqwest::redirect::Policy;
use serde::Serialize;

use pack_app::chat::{ChatThreadManager, CompletionRunner};
use pack_app::config::Config;
use pack_app::database::models::{ChatCompletion, ChatCompletionStatus, ChatThread, User};
use pack_app::http;
use pack_app::state::AppState;

const TEST_EMAIL: &str = "chat-itest@example.com";
const TEST_NAME: &str = "Chat Integration Test";

async fn build_state() -> (AppState, String) {
    set_default_env("SERVICE_SECRET", "dev-secret-change-in-prod");
    set_default_env("ANTHROPIC_API_KEY", "test-anthropic-key");
    set_default_env("VOYAGE_API_KEY", "test-voyage-key");
    set_default_env("GOOGLE_O_AUTH_CLIENT_ID", "test-google-id");
    set_default_env("GOOGLE_O_AUTH_CLIENT_SECRET", "test-google-secret");

    let config = Config::from_env().expect("Config::from_env — did you set DATABASE_URL?");
    let service_secret = config.service_secret.clone();

    let state = AppState::from_config(&config)
        .await
        .expect("AppState::from_config — DB reachable?");

    if User::find_by_email(TEST_EMAIL, &state.database)
        .await
        .expect("find_by_email")
        .is_none()
    {
        User::create(TEST_EMAIL, TEST_NAME, &state.database)
            .await
            .expect("create test user");
    }

    (state, service_secret)
}

async fn spawn_app() -> (SocketAddr, String) {
    let (state, service_secret) = build_state().await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("local_addr");

    let app = http::build_router(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    (addr, service_secret)
}

fn set_default_env(key: &str, value: &str) {
    if std::env::var_os(key).is_none() {
        std::env::set_var(key, value);
    }
}

#[derive(Serialize)]
struct Claims {
    sub: String,
    email: String,
    name: String,
    exp: usize,
}

fn forge_jwt(secret: &str, email: &str) -> String {
    let exp = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 86_400) as usize;
    let claims = Claims {
        sub: "chat-itest".into(),
        email: email.into(),
        name: TEST_NAME.into(),
        exp,
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .expect("jwt encode")
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(Policy::none())
        .build()
        .expect("reqwest client")
}

#[tokio::test]
#[ignore]
async fn create_thread_redirects_to_thread_page() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);

    let resp = client()
        .post(format!("http://{addr}/chat"))
        .header("cookie", format!("session={jwt}"))
        .send()
        .await
        .expect("post /chat");

    assert_eq!(resp.status().as_u16(), 303, "expected 303 See Other");
    let location = resp
        .headers()
        .get("location")
        .expect("location header")
        .to_str()
        .unwrap();
    assert!(
        location.starts_with("/chat/"),
        "expected redirect to /chat/<uuid>, got {location}"
    );
}

#[tokio::test]
#[ignore]
async fn posted_message_renders_on_reload() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let c = client();

    // Create a thread.
    let resp = c
        .post(format!("http://{addr}/chat"))
        .header("cookie", format!("session={jwt}"))
        .send()
        .await
        .expect("post /chat");
    let thread_path = resp
        .headers()
        .get("location")
        .expect("location")
        .to_str()
        .unwrap()
        .to_string();

    // Post a message.
    let needle = "hello from chat-itest";
    let form = [("text", needle)];
    let resp = c
        .post(format!("http://{addr}{thread_path}/messages"))
        .header("cookie", format!("session={jwt}"))
        .form(&form)
        .send()
        .await
        .expect("post message");
    assert_eq!(resp.status().as_u16(), 303);

    // Reload thread page, assert the message text appears.
    let resp = c
        .get(format!("http://{addr}{thread_path}"))
        .header("cookie", format!("session={jwt}"))
        .send()
        .await
        .expect("get thread");
    assert_eq!(resp.status().as_u16(), 200);
    let body = resp.text().await.expect("body");
    assert!(
        body.contains(needle),
        "expected rendered page to contain {needle:?}"
    );
}

#[tokio::test]
#[ignore]
async fn empty_message_is_rejected() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let c = client();

    let resp = c
        .post(format!("http://{addr}/chat"))
        .header("cookie", format!("session={jwt}"))
        .send()
        .await
        .expect("post /chat");
    let thread_path = resp
        .headers()
        .get("location")
        .expect("location")
        .to_str()
        .unwrap()
        .to_string();

    let form = [("text", "   ")];
    let resp = c
        .post(format!("http://{addr}{thread_path}/messages"))
        .header("cookie", format!("session={jwt}"))
        .form(&form)
        .send()
        .await
        .expect("post blank");
    // Handler redirects back without appending.
    assert_eq!(resp.status().as_u16(), 303);

    // Thread page has no user message rendered.
    let resp = c
        .get(format!("http://{addr}{thread_path}"))
        .header("cookie", format!("session={jwt}"))
        .send()
        .await
        .expect("get thread");
    let body = resp.text().await.expect("body");
    assert!(
        body.contains("No messages yet"),
        "expected empty-state in body, got: {body}"
    );
}

/// Send a message via the manager wired with an event bus and assert the
/// `MessageAppended` event fires. Smoke test for Phase 2 SSE plumbing —
/// verifies the runner doesn't need to run for UI updates to stream.
#[tokio::test]
#[ignore]
async fn send_user_message_publishes_chat_event() {
    use pack_app::events::{AppEvent, ChatEvent};

    let (state, _) = build_state().await;
    let user = User::find_by_email(TEST_EMAIL, &state.database)
        .await
        .expect("find user")
        .expect("seeded user");

    let thread = ChatThread::create(user.id(), &state.database)
        .await
        .expect("create thread");

    let mut rx = state.events.subscribe();

    let manager = ChatThreadManager::with_events(state.database.clone(), state.events.clone());
    let (msg, _completion) = manager
        .send_user_message(
            thread.id(),
            user.id(),
            "hi".to_string(),
            &state.ai.completion.model,
        )
        .await
        .expect("send_user_message");

    // The publish is synchronous with respect to the send, so the event
    // must already be in the channel. Use try_recv with a tiny yield.
    tokio::task::yield_now().await;
    let envelope = rx.try_recv().expect("event in channel");
    match envelope.event {
        AppEvent::Chat(ChatEvent::MessageAppended {
            thread_id,
            message_id,
        }) => {
            assert_eq!(thread_id, thread.id());
            assert_eq!(message_id, msg.id());
        }
        other => panic!("expected MessageAppended, got {other:?}"),
    }
}

/// Phase 3 smoke test: pushing a `ChatCompletionTask` enqueues a row on the
/// Apalis job table. We don't spin up the worker here — that's a bigger
/// integration — but we do verify `TaskProducer::push` persists the task so
/// the `send_message` action's new enqueue path is wired to the queue rather
/// than an ad-hoc `tokio::spawn`.
#[tokio::test]
#[ignore]
async fn chat_completion_task_enqueues_onto_apalis() {
    use pack_app::tasks::ChatCompletionTask;

    let (state, _) = build_state().await;
    let user = User::find_by_email(TEST_EMAIL, &state.database)
        .await
        .expect("find user")
        .expect("seeded user");

    let thread = ChatThread::create(user.id(), &state.database)
        .await
        .expect("create thread");

    let manager = ChatThreadManager::new(state.database.clone());
    let (_msg, completion) = manager
        .send_user_message(
            thread.id(),
            user.id(),
            "queue me".to_string(),
            &state.ai.completion.model,
        )
        .await
        .expect("send_user_message");

    let task = ChatCompletionTask::new(completion.id(), user.id());
    state.tasks.push(task).await.expect("push task");

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM apalis.jobs \
         WHERE job_type LIKE '%ChatCompletionTask%' \
           AND convert_from(job, 'UTF8') LIKE $1",
    )
    .bind(format!("%{}%", completion.id()))
    .fetch_one(&*state.database)
    .await
    .expect("count apalis jobs");

    assert!(
        count >= 1,
        "expected a ChatCompletionTask row referencing completion {} on the queue",
        completion.id()
    );
}

/// Drives the Phase 1 tool-use loop end-to-end *without* the HTTP layer.
/// With the dummy ANTHROPIC_API_KEY the provider call fails — the test
/// asserts the runner persists that failure onto the completion row rather
/// than panicking or silently succeeding. Good enough as a wiring smoke
/// test; a full live-tool-call test can land behind a separate env gate.
#[tokio::test]
#[ignore]
async fn runner_marks_completion_failed_on_provider_error() {
    let (state, _) = build_state().await;
    let user = User::find_by_email(TEST_EMAIL, &state.database)
        .await
        .expect("find user")
        .expect("seeded user");

    let thread = ChatThread::create(user.id(), &state.database)
        .await
        .expect("create thread");

    let manager = ChatThreadManager::new(state.database.clone());
    let (_msg, completion) = manager
        .send_user_message(
            thread.id(),
            user.id(),
            "hello runner".to_string(),
            &state.ai.completion.model,
        )
        .await
        .expect("send_user_message");

    assert_eq!(completion.status(), ChatCompletionStatus::Pending);

    let runner = CompletionRunner::new(&state);
    let result = runner.run(completion.id(), &user).await;
    assert!(
        result.is_err(),
        "fake API key should produce a provider error"
    );

    let reloaded = ChatCompletion::find_by_id(completion.id(), &state.database)
        .await
        .expect("reload completion")
        .expect("completion exists");

    assert_eq!(
        reloaded.status(),
        ChatCompletionStatus::Failed,
        "completion must land in a terminal Failed state"
    );
    assert!(
        reloaded.error_kind().is_some(),
        "failed completion must record an error_kind"
    );
    assert!(
        reloaded.finished_at().is_some(),
        "terminal completion must have finished_at"
    );
    assert!(
        reloaded.started_at().is_some(),
        "completion must have been marked Running before failing"
    );
}
