//! Integration tests for the MCP server endpoint.
//!
//! These tests spawn the full Axum app against a real Postgres DB and hit it
//! with `reqwest`. They're `#[ignore]` by default because they require:
//!
//!   - `DATABASE_URL` — Postgres connection string (the same one `make dev` uses)
//!   - (optional) `SERVICE_SECRET` — defaults to `dev-secret-change-in-prod`
//!   - (optional) `VOYAGE_API_KEY`, `GOOGLE_O_AUTH_CLIENT_ID`,
//!     `GOOGLE_O_AUTH_CLIENT_SECRET` — any non-empty value works; MCP doesn't use them.
//!
//! Run with:
//!
//! ```text
//! DATABASE_URL=postgres://... cargo test --test mcp_integration -- --ignored
//! ```

use std::net::SocketAddr;

use jsonwebtoken::{encode, EncodingKey, Header};
use serde::Serialize;
use serde_json::{json, Value};

use pack_app::auth::User;
use pack_app::config::Config;
use pack_app::db::types::Email;
use pack_app::db::Database;
use pack_app::fs::tags::TagDefinition;
use pack_app::fs::FsNode;
use pack_app::fs::FsPath;
use pack_app::server;
use pack_app::state::AppState;

const TEST_EMAIL: &str = "mcp-itest@example.com";
const TEST_NAME: &str = "MCP Integration Test";
const TEST_FS_DIR: &str = "/mcp-itest";
const TEST_FS_DOC: &str = "/mcp-itest/hello.md";
const TEST_FS_CONTENT: &str = "# Hello\nworld";

/// Spin up the app on an ephemeral port. Returns the bound address + service secret.
async fn spawn_app() -> (SocketAddr, String) {
    // Fill in dummies for anything MCP doesn't exercise.
    set_default_env("SERVICE_SECRET", "dev-secret-change-in-prod");
    set_default_env("VOYAGE_API_KEY", "test-voyage-key");
    set_default_env("GOOGLE_O_AUTH_CLIENT_ID", "test-google-id");
    set_default_env("GOOGLE_O_AUTH_CLIENT_SECRET", "test-google-secret");

    let config = Config::from_env().expect("Config::from_env — did you set DATABASE_URL?");
    let service_secret = config.service_secret.clone();

    let state = AppState::from_config(&config)
        .await
        .expect("AppState::from_config — DB reachable?");

    // Ensure the test user exists so RequireUser resolves.
    let email = Email::parse(TEST_EMAIL).expect("valid test email");
    if User::find_by_email(&email, &state.database)
        .await
        .expect("find_by_email")
        .is_none()
    {
        User::create(&email, TEST_NAME, &state.database)
            .await
            .expect("create test user");
    }

    // RequireUser gates on approval (added after these tests were written), so
    // approve the forged test user or every /mcp call 403s.
    sqlx::query("UPDATE users SET approved_at = NOW() WHERE email = $1 AND approved_at IS NULL")
        .bind(TEST_EMAIL)
        .execute(&*state.database)
        .await
        .expect("approve test user");

    seed_fs(&state.database).await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("local_addr");

    let app = server::build_router(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    (addr, service_secret)
}

async fn seed_fs(db: &Database) {
    let email = Email::parse(TEST_EMAIL).expect("valid test email");
    let user_id = User::find_by_email(&email, db)
        .await
        .expect("find test user")
        .expect("test user exists")
        .id();
    let path = FsPath::new(TEST_FS_DOC).expect("valid path");
    FsNode::write(db, &path, Some(TEST_FS_CONTENT), user_id)
        .await
        .expect("seed fs_node");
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

/// Forge a session JWT (HS256) matching `http::auth::Claims` shape.
fn forge_jwt(secret: &str, email: &str) -> String {
    let exp = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 86_400) as usize;
    let claims = Claims {
        sub: "mcp-itest".into(),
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

/// Call a procedure over the plain JSON-RPC `/rpc` transport (raw result, no
/// MCP envelope). The procedures are the same ones `/mcp` serves as tools.
async fn rpc_call(
    client: &reqwest::Client,
    addr: SocketAddr,
    jwt: &str,
    method: &str,
    params: Value,
) -> Value {
    client
        .post(format!("http://{addr}/rpc"))
        .header("content-type", "application/json")
        .header("cookie", format!("session={jwt}"))
        .json(&json!({"jsonrpc":"2.0","id":300,"method":method,"params":params}))
        .send()
        .await
        .expect("request")
        .json()
        .await
        .expect("json")
}

async fn post(
    client: &reqwest::Client,
    addr: SocketAddr,
    jwt: Option<&str>,
    body: Value,
) -> reqwest::Response {
    let mut req = client
        .post(format!("http://{addr}/mcp"))
        .header("content-type", "application/json")
        .json(&body);
    if let Some(jwt) = jwt {
        req = req.header("cookie", format!("session={jwt}"));
    }
    req.send().await.expect("request")
}

#[tokio::test]
#[ignore]
async fn initialize_returns_expected_envelope() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let resp = post(
        &client,
        addr,
        Some(&jwt),
        json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
    )
    .await;
    assert_eq!(resp.status(), 200);

    let body: Value = resp.json().await.expect("json");
    assert_eq!(body["jsonrpc"], "2.0");
    assert_eq!(body["id"], 1);
    assert_eq!(body["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(body["result"]["serverInfo"]["name"], "pack");
    assert!(body["result"]["capabilities"]["tools"].is_object());
}

#[tokio::test]
#[ignore]
async fn tools_list_returns_ping() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body: Value = post(
        &client,
        addr,
        Some(&jwt),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    )
    .await
    .json()
    .await
    .expect("json");

    let tools = body["result"]["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(
        names.contains(&"ping"),
        "tools/list missing ping: {names:?}"
    );
}

#[tokio::test]
#[ignore]
async fn ping_echoes_email() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body: Value = post(
        &client,
        addr,
        Some(&jwt),
        json!({
            "jsonrpc":"2.0","id":3,
            "method":"tools/call",
            "params":{"name":"ping"}
        }),
    )
    .await
    .json()
    .await
    .expect("json");

    let text = body["result"]["content"][0]["text"].as_str().expect("text");
    assert!(text.contains("pong"));
    assert!(text.contains(TEST_EMAIL));
    assert_eq!(body["result"]["isError"], false);
    // 2025-06-18 structured content: the typed result is machine-readable
    // without parsing the text block.
    assert_eq!(body["result"]["structuredContent"]["message"], "pong");
    assert_eq!(body["result"]["structuredContent"]["user"], TEST_EMAIL);
}

#[tokio::test]
#[ignore]
async fn unknown_method_returns_32601() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body: Value = post(
        &client,
        addr,
        Some(&jwt),
        json!({"jsonrpc":"2.0","id":4,"method":"does/not/exist"}),
    )
    .await
    .json()
    .await
    .expect("json");

    assert_eq!(body["error"]["code"], -32601);
}

#[tokio::test]
#[ignore]
async fn unknown_tool_returns_32602() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body: Value = post(
        &client,
        addr,
        Some(&jwt),
        json!({
            "jsonrpc":"2.0","id":5,
            "method":"tools/call",
            "params":{"name":"not-a-tool"}
        }),
    )
    .await
    .json()
    .await
    .expect("json");

    assert_eq!(body["error"]["code"], -32602);
}

#[tokio::test]
#[ignore]
async fn unauthenticated_request_returns_401_bearer_challenge() {
    let (addr, _secret) = spawn_app().await;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();

    let resp = post(
        &client,
        addr,
        None,
        json!({"jsonrpc":"2.0","id":6,"method":"initialize"}),
    )
    .await;

    // /mcp is an API surface: an unauthenticated caller gets 401 + a Bearer
    // challenge so downstream MCP/JSON-RPC clients can authenticate. Only
    // browser routes redirect to /auth/google/login.
    assert_eq!(
        resp.status(),
        401,
        "expected 401 for unauthenticated /mcp, got {}",
        resp.status()
    );
    let www_auth = resp
        .headers()
        .get("www-authenticate")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    assert!(
        www_auth.to_lowercase().contains("bearer"),
        "expected a Bearer challenge, got {www_auth:?}"
    );
}

// ---------------------------------------------------------------------------
// fs tool tests (T-006)
// ---------------------------------------------------------------------------

async fn call_tool(
    client: &reqwest::Client,
    addr: SocketAddr,
    jwt: &str,
    name: &str,
    arguments: Value,
) -> Value {
    post(
        client,
        addr,
        Some(jwt),
        json!({
            "jsonrpc":"2.0","id":100,
            "method":"tools/call",
            "params": { "name": name, "arguments": arguments }
        }),
    )
    .await
    .json()
    .await
    .expect("json")
}

fn tool_text(body: &Value) -> Value {
    let text = body["result"]["content"][0]["text"]
        .as_str()
        .expect("text content");
    serde_json::from_str(text).expect("tool text is JSON")
}

#[tokio::test]
#[ignore]
async fn tools_list_includes_fs_tools() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body: Value = post(
        &client,
        addr,
        Some(&jwt),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
    )
    .await
    .json()
    .await
    .expect("json");

    let names: Vec<&str> = body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for name in [
        "ping",
        "fs_ls",
        "fs_cat",
        "fs_stat",
        "fs_find_by_tags",
        "fs_write",
        "fs_edit",
        "fs_rm",
        "search_documents",
        "list_tags",
        "set_tags",
    ] {
        assert!(
            names.contains(&name),
            "tools/list missing {name}: {names:?}"
        );
    }
}

#[tokio::test]
#[ignore]
async fn fs_ls_root_includes_test_dir() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(&client, addr, &jwt, "fs_ls", json!({ "path": "/" })).await;
    let payload = tool_text(&body);

    let paths: Vec<&str> = payload["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["path"].as_str().unwrap())
        .collect();
    assert!(
        paths.contains(&TEST_FS_DIR),
        "fs_ls / missing {TEST_FS_DIR}: {paths:?}"
    );
}

#[tokio::test]
#[ignore]
async fn fs_cat_returns_seeded_content() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_cat",
        json!({ "path": TEST_FS_DOC }),
    )
    .await;
    let payload = tool_text(&body);

    assert_eq!(payload["path"], TEST_FS_DOC);
    assert_eq!(payload["content"], TEST_FS_CONTENT);
    assert_eq!(payload["truncated"], false);
    assert_eq!(payload["size_bytes"], TEST_FS_CONTENT.len());
}

#[tokio::test]
#[ignore]
async fn fs_stat_returns_metadata() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_stat",
        json!({ "path": TEST_FS_DOC }),
    )
    .await;
    let payload = tool_text(&body);

    assert_eq!(payload["path"], TEST_FS_DOC);
    assert_eq!(payload["kind"], "document");
    assert_eq!(payload["size_bytes"], TEST_FS_CONTENT.len());
    assert!(payload["updated_at"].is_string());
}

#[tokio::test]
#[ignore]
async fn fs_cat_missing_path_is_error() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_cat",
        json!({ "path": "/does-not-exist-xyz-123/file.md" }),
    )
    .await;
    assert_eq!(body["result"]["isError"], true);
    let text = body["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("not found"),
        "expected 'not found' message, got: {text}"
    );
}

#[tokio::test]
#[ignore]
async fn fs_find_by_tags_empty_match_returns_empty_entries() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_find_by_tags",
        json!({ "tags": ["definitely-not-a-real-tag-xyz"] }),
    )
    .await;
    let payload = tool_text(&body);
    assert_eq!(payload["entries"].as_array().unwrap().len(), 0);
}

#[tokio::test]
#[ignore]
async fn fs_ls_missing_path_returns_32602() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(&client, addr, &jwt, "fs_ls", json!({})).await;
    assert_eq!(body["error"]["code"], -32602);
}

// ---------------------------------------------------------------------------
// search_documents tool tests (T-007)
//
// The happy-path test (seed → embed → query → match) needs a real
// VOYAGE_API_KEY because `search_documents` calls the embedder for the query
// and the chunk-embed pipeline calls it for the document. The tests below
// cover the non-network surface (schema, arg validation, empty-query
// shortcut) which all run against any dummy key.
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore]
async fn search_documents_missing_query_returns_32602() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(&client, addr, &jwt, "search_documents", json!({})).await;
    assert_eq!(body["error"]["code"], -32602);
}

#[tokio::test]
#[ignore]
async fn search_documents_empty_query_returns_empty_hits() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    // Empty string short-circuits inside `search_documents` without calling
    // the embedder, so this works with any VOYAGE_API_KEY value.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "search_documents",
        json!({ "query": "" }),
    )
    .await;
    let payload = tool_text(&body);
    assert_eq!(payload["query"], "");
    assert_eq!(payload["hits"].as_array().unwrap().len(), 0);
}

#[tokio::test]
#[ignore]
async fn search_documents_non_integer_limit_returns_32602() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "search_documents",
        json!({ "query": "hello", "limit": "not-a-number" }),
    )
    .await;
    assert_eq!(body["error"]["code"], -32602);
}

/// Unknown tag → isError content, no crash. Uses empty query so we don't
/// hit the embedder.
#[tokio::test]
#[ignore]
async fn search_documents_unknown_tag_returns_is_error() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "search_documents",
        json!({
            "query": "",
            "tags": ["definitely-not-a-real-tag-xyz"],
        }),
    )
    .await;
    assert_eq!(body["result"]["isError"], true);
    let text = body["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("unknown tag"),
        "expected unknown-tag message, got {text:?}"
    );
}

/// Friendly / mixed-case tag input resolves to canonical name in the echo'd
/// payload. Empty query, so no embedder call — we're asserting the tag
/// resolver maps case-insensitively.
#[tokio::test]
#[ignore]
async fn search_documents_friendly_case_resolves_to_canonical() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let db = seeded_db().await;
    seed_tag(&db, "mcp-itest-alpha", "#111111", None).await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "search_documents",
        json!({
            "query": "",
            "tags": ["MCP-ITEST-ALPHA"],
            "match": "all",
        }),
    )
    .await;
    let payload = tool_text(&body);
    assert_eq!(payload["match"], "all");
    let resolved = payload["tags"].as_array().expect("tags echoed");
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0], "mcp-itest-alpha");
    // Empty query → no hits regardless of filter.
    assert_eq!(payload["hits"].as_array().unwrap().len(), 0);
}

/// Invalid `match` value (not "all" or "any") → -32602.
#[tokio::test]
#[ignore]
async fn search_documents_invalid_match_returns_32602() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "search_documents",
        json!({ "query": "hi", "match": "fuzzy" }),
    )
    .await;
    assert_eq!(body["error"]["code"], -32602);
}

// ---------------------------------------------------------------------------
// list_tags tool tests (T-011)
// ---------------------------------------------------------------------------

/// Seed a unique active tag for `list_tags` tests. Returns the unique name so
/// tests can assert on it without colliding with other suites' seeded tags.
/// The `list_tags` tests operate over the whole `tag_definition` table and
/// tolerate extra rows left by other tests.
async fn seed_tag(db: &Database, name: &str, color: &str, desc: Option<&str>) {
    let email = Email::parse(TEST_EMAIL).expect("valid test email");
    let user_id = User::find_by_email(&email, db)
        .await
        .expect("find test user")
        .expect("test user exists")
        .id();
    if TagDefinition::find(name, user_id, db)
        .await
        .ok()
        .flatten()
        .is_none()
    {
        TagDefinition::create(
            &pack_app::fs::tags::parse(name).expect("valid test tag"),
            color,
            desc,
            user_id,
            db,
        )
        .await
        .expect("seed tag");
    }
}

async fn seeded_db() -> Database {
    set_default_env("SERVICE_SECRET", "dev-secret-change-in-prod");
    set_default_env("VOYAGE_API_KEY", "test-voyage-key");
    set_default_env("GOOGLE_O_AUTH_CLIENT_ID", "test-google-id");
    set_default_env("GOOGLE_O_AUTH_CLIENT_SECRET", "test-google-secret");
    let config = Config::from_env().expect("config");
    Database::connect(&config.database_url).await.expect("db")
}

#[tokio::test]
#[ignore]
async fn list_tags_includes_seeded_active_tag() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let db = seeded_db().await;
    seed_tag(&db, "mcp-itest-alpha", "#111111", Some("alpha desc")).await;

    let body = call_tool(&client, addr, &jwt, "list_tags", json!({})).await;
    let payload = tool_text(&body);
    let tags = payload["tags"].as_array().expect("tags array");
    let found = tags
        .iter()
        .find(|t| t["name"] == "mcp-itest-alpha")
        .expect("seeded tag in list");
    assert_eq!(found["color"], "#111111");
    assert_eq!(found["description"], "alpha desc");
    assert!(found["id"].is_string());
    assert!(found["created_at"].is_string());
    assert!(found["updated_at"].is_string());
    assert!(found["archived_at"].is_null());
}

#[tokio::test]
#[ignore]
async fn list_tags_excludes_archived_by_default() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let db = seeded_db().await;
    seed_tag(&db, "mcp-itest-archived", "#222222", None).await;
    let user_id = User::find_by_email(&Email::parse(TEST_EMAIL).expect("valid test email"), &db)
        .await
        .expect("find test user")
        .expect("test user exists")
        .id();
    let tag = TagDefinition::find("mcp-itest-archived", user_id, &db)
        .await
        .expect("find")
        .expect("seeded");
    if !tag.is_archived() {
        TagDefinition::archive(tag.id(), user_id, &db)
            .await
            .expect("archive");
    }

    // Default: archived excluded.
    let body = call_tool(&client, addr, &jwt, "list_tags", json!({})).await;
    let tags = tool_text(&body)["tags"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        tags.iter().all(|t| t["name"] != "mcp-itest-archived"),
        "archived tag should be excluded by default: {tags:?}"
    );

    // With include_archived=true: present.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "list_tags",
        json!({ "include_archived": true }),
    )
    .await;
    let tags = tool_text(&body)["tags"].as_array().cloned().unwrap();
    let archived = tags
        .iter()
        .find(|t| t["name"] == "mcp-itest-archived")
        .expect("archived tag present");
    assert!(archived["archived_at"].is_string());
}

#[tokio::test]
#[ignore]
async fn list_tags_prefix_filter_is_case_insensitive() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let db = seeded_db().await;
    seed_tag(&db, "mcp-itest-prefix-a", "#333333", None).await;
    seed_tag(&db, "mcp-itest-prefix-b", "#444444", None).await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "list_tags",
        json!({ "prefix": "MCP-ITEST-PREFIX" }),
    )
    .await;
    let tags = tool_text(&body)["tags"].as_array().cloned().unwrap();
    let names: Vec<&str> = tags.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(
        names.contains(&"mcp-itest-prefix-a"),
        "prefix match missing: {names:?}"
    );
    assert!(
        names.contains(&"mcp-itest-prefix-b"),
        "prefix match missing: {names:?}"
    );
    // Prefix is strict — should not pull in unrelated tags.
    assert!(
        names.iter().all(|n| n.starts_with("mcp-itest-prefix")),
        "prefix filter leaked non-matching tags: {names:?}"
    );
}

#[tokio::test]
#[ignore]
async fn list_tags_empty_prefix_behaves_like_unset() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let db = seeded_db().await;
    seed_tag(&db, "mcp-itest-any", "#555555", None).await;

    let body = call_tool(&client, addr, &jwt, "list_tags", json!({ "prefix": "" })).await;
    let tags = tool_text(&body)["tags"].as_array().cloned().unwrap();
    assert!(
        tags.iter().any(|t| t["name"] == "mcp-itest-any"),
        "empty-prefix should return all active tags"
    );
}

#[tokio::test]
#[ignore]
async fn list_tags_include_archived_non_boolean_returns_32602() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "list_tags",
        json!({ "include_archived": "yes" }),
    )
    .await;
    assert_eq!(body["error"]["code"], -32602);
}

// ---------------------------------------------------------------------------
// fs_write / fs_rm / set_tags (T-039)
// ---------------------------------------------------------------------------

/// Helper: extract `isError` from an MCP tool result envelope.
fn tool_is_error(body: &Value) -> bool {
    body["result"]["isError"].as_bool().unwrap_or(false)
}

#[tokio::test]
#[ignore]
async fn fs_write_creates_then_overwrite_guard_blocks_clobber() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/fs_write_create.md";
    // Pre-clean from any prior run.
    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;

    // First write succeeds.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_write",
        json!({ "path": path, "content": "v1" }),
    )
    .await;
    assert!(!tool_is_error(&body), "first write should succeed: {body}");
    let payload = tool_text(&body);
    assert_eq!(payload["path"], path);
    assert_eq!(payload["indexing"], "queued");

    // Second write without overwrite is blocked.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_write",
        json!({ "path": path, "content": "v2" }),
    )
    .await;
    assert!(
        tool_is_error(&body),
        "overwrite without flag must be an error: {body}"
    );

    // Cleanup.
    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
}

#[tokio::test]
#[ignore]
async fn fs_write_with_overwrite_replaces_content() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/fs_write_overwrite.md";
    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;

    let _ = call_tool(
        &client,
        addr,
        &jwt,
        "fs_write",
        json!({ "path": path, "content": "old" }),
    )
    .await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_write",
        json!({ "path": path, "content": "new", "overwrite": true }),
    )
    .await;
    assert!(
        !tool_is_error(&body),
        "overwrite=true should succeed: {body}"
    );

    let cat = call_tool(&client, addr, &jwt, "fs_cat", json!({ "path": path })).await;
    let payload = tool_text(&cat);
    assert_eq!(payload["content"], "new");

    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
}

#[tokio::test]
#[ignore]
async fn fs_write_with_tags_applies_them_atomically() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    // Seed a tag definition (set_tags rejects unknown tag names).
    let tag_name = "mcp-itest-write-tag";
    seed_tag(&seeded_db().await, tag_name, "#888", None).await;

    let path = "/mcp-itest/fs_write_tags.md";
    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_write",
        json!({ "path": path, "content": "tagged", "tags": [tag_name] }),
    )
    .await;
    assert!(!tool_is_error(&body), "write with tags failed: {body}");
    let payload = tool_text(&body);
    let tags: Vec<&str> = payload["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(tags.contains(&tag_name), "tag not applied: {tags:?}");

    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
}

#[tokio::test]
#[ignore]
async fn fs_rm_removes_document() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/fs_rm_doc.md";
    let _ = call_tool(
        &client,
        addr,
        &jwt,
        "fs_write",
        json!({ "path": path, "content": "bye" }),
    )
    .await;

    let body = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
    assert!(!tool_is_error(&body), "rm should succeed: {body}");

    // Subsequent stat yields a not-found error envelope.
    let stat = call_tool(&client, addr, &jwt, "fs_stat", json!({ "path": path })).await;
    assert!(
        tool_is_error(&stat),
        "stat after rm should be error: {stat}"
    );
}

#[tokio::test]
#[ignore]
async fn set_tags_replaces_tag_set() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let db = seeded_db().await;
    seed_tag(&db, "mcp-itest-set-a", "#888", None).await;
    seed_tag(&db, "mcp-itest-set-b", "#888", None).await;

    let path = "/mcp-itest/set_tags_doc.md";
    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
    let _ = call_tool(
        &client,
        addr,
        &jwt,
        "fs_write",
        json!({ "path": path, "content": "x", "tags": ["mcp-itest-set-a"] }),
    )
    .await;

    // Replace with just `b` — `a` must drop, not merge.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "set_tags",
        json!({ "path": path, "tags": ["mcp-itest-set-b"] }),
    )
    .await;
    assert!(!tool_is_error(&body), "set_tags failed: {body}");
    let payload = tool_text(&body);
    let tags: Vec<&str> = payload["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(tags, vec!["mcp-itest-set-b"]);

    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
}

#[tokio::test]
#[ignore]
async fn set_tags_unknown_path_is_error() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "set_tags",
        json!({ "path": "/nope-mcp-itest.md", "tags": [] }),
    )
    .await;
    assert!(tool_is_error(&body), "missing path should be error: {body}");
}

// ---------------------------------------------------------------------------
// fs_edit (T-040)
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore]
async fn fs_edit_replaces_unique_substring() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/fs_edit_unique.md";
    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
    let _ = call_tool(
        &client,
        addr,
        &jwt,
        "fs_write",
        json!({ "path": path, "content": "alpha bravo charlie" }),
    )
    .await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_edit",
        json!({ "path": path, "old_str": "bravo", "new_str": "BRAVO" }),
    )
    .await;
    assert!(!tool_is_error(&body), "edit should succeed: {body}");
    let payload = tool_text(&body);
    assert_eq!(payload["new_size_bytes"], "alpha BRAVO charlie".len());

    let cat = call_tool(&client, addr, &jwt, "fs_cat", json!({ "path": path })).await;
    let read = tool_text(&cat);
    assert_eq!(read["content"], "alpha BRAVO charlie");

    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
}

#[tokio::test]
#[ignore]
async fn fs_edit_non_unique_old_str_errors() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/fs_edit_dup.md";
    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
    let _ = call_tool(
        &client,
        addr,
        &jwt,
        "fs_write",
        json!({ "path": path, "content": "x x x" }),
    )
    .await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_edit",
        json!({ "path": path, "old_str": "x", "new_str": "y" }),
    )
    .await;
    assert!(tool_is_error(&body), "non-unique should error: {body}");

    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
}

#[tokio::test]
#[ignore]
async fn fs_edit_missing_old_str_errors() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/fs_edit_miss.md";
    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
    let _ = call_tool(
        &client,
        addr,
        &jwt,
        "fs_write",
        json!({ "path": path, "content": "hello" }),
    )
    .await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "fs_edit",
        json!({ "path": path, "old_str": "missing", "new_str": "x" }),
    )
    .await;
    assert!(tool_is_error(&body), "missing old_str should error: {body}");

    let _ = call_tool(&client, addr, &jwt, "fs_rm", json!({ "path": path })).await;
}

// ---------------------------------------------------------------------------
// /rpc transport — the same procedures served as plain JSON-RPC (raw result)
// ---------------------------------------------------------------------------

/// `/rpc` returns the procedure's structured output directly as `result` — no
/// MCP `content`/`structuredContent`/`isError` envelope.
#[tokio::test]
#[ignore]
async fn rpc_ping_returns_raw_result() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = rpc_call(&client, addr, &jwt, "ping", json!({})).await;
    assert_eq!(body["jsonrpc"], "2.0");
    assert_eq!(body["result"]["message"], "pong");
    assert_eq!(body["result"]["user"], TEST_EMAIL);
    // Raw result — not wrapped in the MCP envelope.
    assert!(body["result"]["content"].is_null());
    assert!(body["result"]["structuredContent"].is_null());
}

/// A real data procedure (`fs_cat`) over `/rpc` returns its typed JSON directly.
#[tokio::test]
#[ignore]
async fn rpc_fs_cat_returns_document() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = rpc_call(
        &client,
        addr,
        &jwt,
        "fs_cat",
        json!({ "path": TEST_FS_DOC }),
    )
    .await;
    assert_eq!(body["result"]["path"], TEST_FS_DOC);
    assert_eq!(body["result"]["content"], TEST_FS_CONTENT);
}

/// Unknown method → JSON-RPC `-32601` (method not found).
#[tokio::test]
#[ignore]
async fn rpc_unknown_method_returns_32601() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = rpc_call(&client, addr, &jwt, "does_not_exist", json!({})).await;
    assert_eq!(body["error"]["code"], -32601);
}

/// A domain failure (missing doc) surfaces as a JSON-RPC error on `/rpc`
/// (`-32000`), where `/mcp` would instead return an `isError` result.
#[tokio::test]
#[ignore]
async fn rpc_fs_cat_missing_path_is_jsonrpc_error() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = rpc_call(
        &client,
        addr,
        &jwt,
        "fs_cat",
        json!({ "path": "/does-not-exist-rpc-xyz/file.md" }),
    )
    .await;
    assert_eq!(body["error"]["code"], -32000);
    assert!(body["error"]["message"]
        .as_str()
        .unwrap_or("")
        .contains("not found"));
}

/// Missing required param → JSON-RPC `-32602` (invalid params), produced by
/// typed deserialization of the procedure's input.
#[tokio::test]
#[ignore]
async fn rpc_missing_required_param_returns_32602() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = rpc_call(&client, addr, &jwt, "fs_cat", json!({})).await;
    assert_eq!(body["error"]["code"], -32602);
}

#[tokio::test]
#[ignore]
async fn lock_flow_freezes_and_releases_a_document() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();
    let path = "/mcp-itest/lock-me.md";

    // Create, then lock.
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::fs::write::NAME,
        json!({"path": path, "content": "final", "overwrite": true}),
    )
    .await;
    assert!(res["error"].is_null(), "write: {res}");
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::fs::lock::NAME,
        json!({"path": path}),
    )
    .await;
    assert!(res["error"].is_null(), "lock: {res}");
    assert!(!res["result"]["locked_at"].as_str().unwrap().is_empty());

    // Writes, edits, and deletion refuse while locked.
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::fs::write::NAME,
        json!({"path": path, "content": "sneaky", "overwrite": true}),
    )
    .await;
    assert!(
        res["error"]["message"].as_str().unwrap().contains("locked"),
        "write while locked: {res}"
    );
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::fs::edit::NAME,
        json!({"path": path, "old_str": "final", "new_str": "sneaky"}),
    )
    .await;
    assert!(
        res["error"]["message"].as_str().unwrap().contains("locked"),
        "edit while locked: {res}"
    );
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::fs::rm::NAME,
        json!({"path": path}),
    )
    .await;
    assert!(
        res["error"]["message"].as_str().unwrap().contains("locked"),
        "rm while locked: {res}"
    );

    // fs_stat reports the lock.
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::fs::stat::NAME,
        json!({"path": path}),
    )
    .await;
    assert_eq!(res["result"]["locked"], true, "stat: {res}");

    // Unlock releases everything.
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::fs::unlock::NAME,
        json!({"path": path}),
    )
    .await;
    assert!(res["error"].is_null(), "unlock: {res}");
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::fs::write::NAME,
        json!({"path": path, "content": "v2", "overwrite": true}),
    )
    .await;
    assert!(res["error"].is_null(), "write after unlock: {res}");
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::fs::rm::NAME,
        json!({"path": path}),
    )
    .await;
    assert!(res["error"].is_null(), "rm after unlock: {res}");
}
