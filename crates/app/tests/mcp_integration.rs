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
async fn tools_list_returns_whoami() {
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
        names.contains(&"whoami"),
        "tools/list missing whoami: {names:?}"
    );
}

#[tokio::test]
#[ignore]
async fn whoami_returns_identity() {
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
            "params":{"name":"whoami"}
        }),
    )
    .await
    .json()
    .await
    .expect("json");

    let text = body["result"]["content"][0]["text"].as_str().expect("text");
    assert!(text.contains(TEST_EMAIL));
    assert_eq!(body["result"]["isError"], false);
    // 2025-06-18 structured content: the typed result is machine-readable
    // without parsing the text block.
    assert_eq!(body["result"]["structuredContent"]["email"], TEST_EMAIL);
    assert_eq!(body["result"]["structuredContent"]["name"], TEST_NAME);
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
// Document tool tests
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
async fn tools_list_includes_document_tools() {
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
        "whoami",
        "get_document",
        "list_documents",
        "ls",
        "create_document",
        "update_document",
        "mkdir",
        "mv",
        "copy_document",
        "rm",
        "patch_document_content",
        "replace_document_content",
        "insert_document_content",
        "replace_document_section",
        "search_documents",
        "search_chunks",
        "list_tags",
        "get_tags",
    ] {
        assert!(
            names.contains(&name),
            "tools/list missing {name}: {names:?}"
        );
    }
    // The old filesystem-style names are gone, not aliased.
    for gone in ["fs_cat", "fs_write", "fs_edit", "set_tags"] {
        assert!(!names.contains(&gone), "tools/list still has {gone}");
    }
}

#[tokio::test]
#[ignore]
async fn ls_root_includes_test_dir() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    // No path means the root.
    let body = call_tool(&client, addr, &jwt, "ls", json!({})).await;
    let payload = tool_text(&body);
    assert_eq!(payload["path"], "/");

    let dir = payload["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"] == TEST_FS_DIR)
        .unwrap_or_else(|| panic!("ls / missing {TEST_FS_DIR}: {payload}"));
    assert_eq!(dir["kind"], "folder");
    assert!(dir["id"].is_string());
}

#[tokio::test]
#[ignore]
async fn get_document_returns_seeded_content() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "get_document",
        json!({ "document": { "path": TEST_FS_DOC } }),
    )
    .await;
    let payload = tool_text(&body);

    assert_eq!(payload["path"], TEST_FS_DOC);
    assert_eq!(payload["name"], "hello.md");
    assert_eq!(payload["content"], TEST_FS_CONTENT);
    assert_eq!(payload["truncated"], false);
    assert_eq!(payload["locked"], false);
    assert_eq!(payload["size_bytes"], TEST_FS_CONTENT.len());

    // The id from a path read addresses the same document.
    let id = payload["id"].as_str().expect("id").to_string();
    let by_id = call_tool(
        &client,
        addr,
        &jwt,
        "get_document",
        json!({ "document": { "id": id } }),
    )
    .await;
    assert_eq!(tool_text(&by_id)["path"], TEST_FS_DOC);
}

#[tokio::test]
#[ignore]
async fn get_document_missing_is_error() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    for document in [
        json!({ "path": "/does-not-exist-xyz-123/file.md" }),
        json!({ "id": "00000000-0000-4000-8000-000000000000" }),
    ] {
        let body = call_tool(
            &client,
            addr,
            &jwt,
            "get_document",
            json!({ "document": document }),
        )
        .await;
        assert_eq!(body["result"]["isError"], true, "{body}");
        let text = body["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("not found"),
            "expected 'not found' message, got: {text}"
        );
    }
}

#[tokio::test]
#[ignore]
async fn get_document_refuses_a_folder() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "get_document",
        json!({ "document": { "path": TEST_FS_DIR } }),
    )
    .await;
    assert_eq!(body["result"]["isError"], true, "{body}");
}

#[tokio::test]
#[ignore]
async fn document_ref_needs_exactly_an_id_or_a_path() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    for arguments in [
        json!({}),
        json!({ "document": {} }),
        json!({ "document": TEST_FS_DOC }),
    ] {
        let body = call_tool(&client, addr, &jwt, "get_document", arguments.clone()).await;
        assert_eq!(body["error"]["code"], -32602, "{arguments}: {body}");
    }
}

#[tokio::test]
#[ignore]
async fn list_documents_pages_under_a_folder() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let dir = "/mcp-itest/list";
    let _ = call_tool(
        &client,
        addr,
        &jwt,
        "rm",
        json!({ "document": { "path": dir }, "recursive": true }),
    )
    .await;
    for name in ["a.md", "b.md", "sub/c.md"] {
        let body = call_tool(
            &client,
            addr,
            &jwt,
            "create_document",
            json!({ "path": format!("{dir}/{name}"), "content": name }),
        )
        .await;
        assert!(!tool_is_error(&body), "create {name}: {body}");
    }

    let first = tool_text(
        &call_tool(
            &client,
            addr,
            &jwt,
            "list_documents",
            json!({ "path": dir, "limit": 2 }),
        )
        .await,
    );
    assert_eq!(first["total"], 3, "{first}");
    let paths: Vec<&str> = first["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, vec!["/mcp-itest/list/a.md", "/mcp-itest/list/b.md"]);
    // Items carry no content.
    assert!(first["items"][0]["content"].is_null());

    let cursor = first["next_cursor"].as_str().expect("a second page");
    let second = tool_text(
        &call_tool(
            &client,
            addr,
            &jwt,
            "list_documents",
            json!({ "path": dir, "limit": 2, "cursor": cursor }),
        )
        .await,
    );
    // Folders are never listed: the last item is the nested document.
    assert_eq!(second["items"].as_array().unwrap().len(), 1, "{second}");
    assert_eq!(second["items"][0]["path"], "/mcp-itest/list/sub/c.md");
    assert!(second["next_cursor"].is_null());

    let _ = call_tool(
        &client,
        addr,
        &jwt,
        "rm",
        json!({ "document": { "path": dir }, "recursive": true }),
    )
    .await;
}

#[tokio::test]
#[ignore]
async fn list_documents_unmatched_tag_is_empty() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "list_documents",
        json!({ "tags": ["definitely-not-a-real-tag-xyz"] }),
    )
    .await;
    let payload = tool_text(&body);
    assert_eq!(payload["items"].as_array().unwrap().len(), 0);
    assert_eq!(payload["total"], 0);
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

/// Remove whatever a prior run left at `path`; missing is fine.
async fn clean(client: &reqwest::Client, addr: SocketAddr, jwt: &str, path: &str) {
    let _ = call_tool(
        client,
        addr,
        jwt,
        "rm",
        json!({ "document": { "path": path }, "recursive": true }),
    )
    .await;
}

/// Create a document, asserting success; returns its summary.
async fn create(
    client: &reqwest::Client,
    addr: SocketAddr,
    jwt: &str,
    path: &str,
    content: &str,
) -> Value {
    clean(client, addr, jwt, path).await;
    let body = call_tool(
        client,
        addr,
        jwt,
        "create_document",
        json!({ "path": path, "content": content }),
    )
    .await;
    assert!(!tool_is_error(&body), "create {path}: {body}");
    tool_text(&body)
}

async fn content_of(client: &reqwest::Client, addr: SocketAddr, jwt: &str, path: &str) -> String {
    let body = call_tool(
        client,
        addr,
        jwt,
        "get_document",
        json!({ "document": { "path": path } }),
    )
    .await;
    assert!(!tool_is_error(&body), "get {path}: {body}");
    tool_text(&body)["content"].as_str().unwrap().to_string()
}

#[tokio::test]
#[ignore]
async fn create_document_refuses_a_taken_path() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/create_taken.md";
    let created = create(&client, addr, &jwt, path, "v1").await;
    assert_eq!(created["path"], path);
    assert_eq!(created["name"], "create_taken.md");
    assert!(created["id"].is_string());

    // A second create never overwrites.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "create_document",
        json!({ "path": path, "content": "v2" }),
    )
    .await;
    assert!(tool_is_error(&body), "taken path must be refused: {body}");
    assert_eq!(content_of(&client, addr, &jwt, path).await, "v1");

    clean(&client, addr, &jwt, path).await;
}

#[tokio::test]
#[ignore]
async fn create_document_makes_parent_folders() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let dir = "/mcp-itest/create_parents";
    clean(&client, addr, &jwt, dir).await;
    create(&client, addr, &jwt, &format!("{dir}/deep/note.md"), "x").await;

    let ls = tool_text(&call_tool(&client, addr, &jwt, "ls", json!({ "path": dir })).await);
    assert_eq!(ls["entries"][0]["path"], format!("{dir}/deep"));
    assert_eq!(ls["entries"][0]["kind"], "folder");

    clean(&client, addr, &jwt, dir).await;
}

#[tokio::test]
#[ignore]
async fn create_document_with_tags_applies_them() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    // Seed a tag definition (unknown tag names are rejected).
    let tag_name = "mcp-itest-write-tag";
    seed_tag(&seeded_db().await, tag_name, "#888", None).await;

    let path = "/mcp-itest/create_tags.md";
    clean(&client, addr, &jwt, path).await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "create_document",
        json!({ "path": path, "content": "tagged", "tags": [tag_name] }),
    )
    .await;
    assert!(!tool_is_error(&body), "create with tags failed: {body}");
    let payload = tool_text(&body);
    let tags: Vec<&str> = payload["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(tags.contains(&tag_name), "tag not applied: {tags:?}");

    clean(&client, addr, &jwt, path).await;
}

#[tokio::test]
#[ignore]
async fn rm_removes_document_and_guards_folders() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let dir = "/mcp-itest/rm_dir";
    let path = "/mcp-itest/rm_dir/doc.md";
    create(&client, addr, &jwt, path, "bye").await;

    // A folder with something in it needs `recursive`.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "rm",
        json!({ "document": { "path": dir } }),
    )
    .await;
    assert!(tool_is_error(&body), "non-empty folder: {body}");

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "rm",
        json!({ "document": { "path": path } }),
    )
    .await;
    assert!(!tool_is_error(&body), "rm should succeed: {body}");
    assert_eq!(tool_text(&body)["removed"], true);

    let get = call_tool(
        &client,
        addr,
        &jwt,
        "get_document",
        json!({ "document": { "path": path } }),
    )
    .await;
    assert!(tool_is_error(&get), "get after rm should be error: {get}");

    clean(&client, addr, &jwt, dir).await;
}

#[tokio::test]
#[ignore]
async fn mv_keeps_the_id_and_refuses_a_taken_path() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let (from, to, taken) = (
        "/mcp-itest/mv_from.md",
        "/mcp-itest/mv_to/renamed.md",
        "/mcp-itest/mv_taken.md",
    );
    clean(&client, addr, &jwt, "/mcp-itest/mv_to").await;
    let created = create(&client, addr, &jwt, from, "moving").await;
    create(&client, addr, &jwt, taken, "here first").await;
    let id = created["id"].as_str().unwrap().to_string();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "mv",
        json!({ "document": { "path": from }, "new_path": taken }),
    )
    .await;
    assert!(tool_is_error(&body), "mv onto a taken path: {body}");

    // Addressed by id, into a folder that already exists.
    let made = call_tool(
        &client,
        addr,
        &jwt,
        "mkdir",
        json!({ "path": "/mcp-itest/mv_to" }),
    )
    .await;
    assert!(!tool_is_error(&made), "mkdir: {made}");
    assert_eq!(tool_text(&made)["kind"], "folder");

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "mv",
        json!({ "document": { "id": id }, "new_path": to }),
    )
    .await;
    assert!(!tool_is_error(&body), "mv: {body}");
    let moved = tool_text(&body);
    assert_eq!(moved["path"], to);
    assert_eq!(moved["id"], id.as_str());
    assert_eq!(content_of(&client, addr, &jwt, to).await, "moving");

    clean(&client, addr, &jwt, "/mcp-itest/mv_to").await;
    clean(&client, addr, &jwt, taken).await;
}

#[tokio::test]
#[ignore]
async fn copy_document_makes_an_independent_copy() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let (src, dst) = ("/mcp-itest/copy_src.md", "/mcp-itest/copy_dst.md");
    clean(&client, addr, &jwt, dst).await;
    let source = create(&client, addr, &jwt, src, "original").await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "copy_document",
        json!({ "document": { "path": src }, "new_path": dst }),
    )
    .await;
    assert!(!tool_is_error(&body), "copy: {body}");
    let copy = tool_text(&body);
    assert_eq!(copy["path"], dst);
    assert_ne!(copy["id"], source["id"]);
    assert_eq!(content_of(&client, addr, &jwt, dst).await, "original");

    // A second copy to the same place is refused.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "copy_document",
        json!({ "document": { "path": src }, "new_path": dst }),
    )
    .await;
    assert!(tool_is_error(&body), "copy onto a taken path: {body}");

    clean(&client, addr, &jwt, src).await;
    clean(&client, addr, &jwt, dst).await;
}

#[tokio::test]
#[ignore]
async fn update_document_replaces_tag_set() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let db = seeded_db().await;
    seed_tag(&db, "mcp-itest-set-a", "#888", None).await;
    seed_tag(&db, "mcp-itest-set-b", "#888", None).await;

    let path = "/mcp-itest/update_tags_doc.md";
    clean(&client, addr, &jwt, path).await;
    let _ = call_tool(
        &client,
        addr,
        &jwt,
        "create_document",
        json!({ "path": path, "content": "x", "tags": ["mcp-itest-set-a"] }),
    )
    .await;

    // Replace with just `b` — `a` must drop, not merge.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "update_document",
        json!({ "document": { "path": path }, "tags": ["mcp-itest-set-b"] }),
    )
    .await;
    assert!(!tool_is_error(&body), "update_document failed: {body}");
    let payload = tool_text(&body);
    let tags: Vec<&str> = payload["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(tags, vec!["mcp-itest-set-b"]);
    // Tags only: the lock state and content are untouched.
    assert_eq!(payload["locked"], false);
    assert_eq!(content_of(&client, addr, &jwt, path).await, "x");

    clean(&client, addr, &jwt, path).await;
}

#[tokio::test]
#[ignore]
async fn update_document_unknown_path_is_error() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "update_document",
        json!({ "document": { "path": "/nope-mcp-itest.md" }, "tags": [] }),
    )
    .await;
    assert!(tool_is_error(&body), "missing path should be error: {body}");
}

// ---------------------------------------------------------------------------
// Content edits
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore]
async fn patch_replaces_unique_snippet() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/patch_unique.md";
    create(&client, addr, &jwt, path, "alpha bravo charlie").await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "patch_document_content",
        json!({ "document": { "path": path }, "find": "bravo", "replace": "BRAVO" }),
    )
    .await;
    assert!(!tool_is_error(&body), "patch should succeed: {body}");
    let payload = tool_text(&body);
    assert_eq!(payload["old_size_bytes"], "alpha bravo charlie".len());
    assert_eq!(payload["new_size_bytes"], "alpha BRAVO charlie".len());
    assert_eq!(payload["indexing"], "queued");
    assert_eq!(
        content_of(&client, addr, &jwt, path).await,
        "alpha BRAVO charlie"
    );

    clean(&client, addr, &jwt, path).await;
}

#[tokio::test]
#[ignore]
async fn patch_ambiguous_snippet_errors_unless_jump_picks_one() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/patch_dup.md";
    create(&client, addr, &jwt, path, "one: x\ntwo: x\nthree: x").await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "patch_document_content",
        json!({ "document": { "path": path }, "find": "x", "replace": "y" }),
    )
    .await;
    assert!(tool_is_error(&body), "non-unique should error: {body}");

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "patch_document_content",
        json!({ "document": { "path": path }, "find": "x", "replace": "y", "jump": "two:" }),
    )
    .await;
    assert!(!tool_is_error(&body), "jump should pick a match: {body}");
    assert_eq!(
        content_of(&client, addr, &jwt, path).await,
        "one: x\ntwo: y\nthree: x"
    );

    clean(&client, addr, &jwt, path).await;
}

#[tokio::test]
#[ignore]
async fn patch_missing_snippet_errors() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/patch_miss.md";
    create(&client, addr, &jwt, path, "hello").await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "patch_document_content",
        json!({ "document": { "path": path }, "find": "missing", "replace": "x" }),
    )
    .await;
    assert!(tool_is_error(&body), "missing find should error: {body}");
    assert_eq!(content_of(&client, addr, &jwt, path).await, "hello");

    clean(&client, addr, &jwt, path).await;
}

#[tokio::test]
#[ignore]
async fn replace_content_rewrites_an_existing_document_only() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/replace_content.md";
    create(&client, addr, &jwt, path, "old").await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "replace_document_content",
        json!({ "document": { "path": path }, "content": "new" }),
    )
    .await;
    assert!(!tool_is_error(&body), "replace should succeed: {body}");
    assert_eq!(content_of(&client, addr, &jwt, path).await, "new");

    // It never creates.
    let missing = "/mcp-itest/replace_content_missing.md";
    clean(&client, addr, &jwt, missing).await;
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "replace_document_content",
        json!({ "document": { "path": missing }, "content": "new" }),
    )
    .await;
    assert!(tool_is_error(&body), "replace must not create: {body}");

    clean(&client, addr, &jwt, path).await;
}

#[tokio::test]
#[ignore]
async fn insert_adds_text_at_start_end_and_below_a_heading() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/insert.md";
    create(
        &client,
        addr,
        &jwt,
        path,
        "# Notes\n\nintro\n\n## Later\n\nlater body\n",
    )
    .await;

    for arguments in [
        json!({ "document": { "path": path }, "content": "TOP", "position": "start" }),
        json!({ "document": { "path": path }, "content": "BOTTOM", "position": "end" }),
        json!({ "document": { "path": path }, "content": "UNDER", "position": "after_heading", "heading": ["Later"] }),
    ] {
        let body = call_tool(&client, addr, &jwt, "insert_document_content", arguments).await;
        assert!(!tool_is_error(&body), "insert: {body}");
    }

    let text = content_of(&client, addr, &jwt, path).await;
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle} missing from {text:?}"))
    };
    assert!(at("TOP") < at("# Notes"), "{text:?}");
    assert!(at("## Later") < at("UNDER"), "{text:?}");
    assert!(at("UNDER") < at("later body"), "{text:?}");
    assert!(at("later body") < at("BOTTOM"), "{text:?}");

    // `after_heading` without a heading is a bad call, not a silent append.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "insert_document_content",
        json!({ "document": { "path": path }, "content": "X", "position": "after_heading" }),
    )
    .await;
    assert_eq!(body["error"]["code"], -32602, "{body}");

    clean(&client, addr, &jwt, path).await;
}

#[tokio::test]
#[ignore]
async fn replace_section_rewrites_and_deletes_one_section() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let path = "/mcp-itest/section.md";
    create(
        &client,
        addr,
        &jwt,
        path,
        "# Doc\n\nintro\n\n## Keep\n\nkept\n\n## Change\n\nold body\n\n### Sub\n\nold sub\n\n## Drop\n\ndropped\n",
    )
    .await;

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "replace_document_section",
        json!({ "document": { "path": path }, "heading": ["Doc", "Change"], "content": "new body" }),
    )
    .await;
    assert!(!tool_is_error(&body), "rewrite section: {body}");

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "replace_document_section",
        json!({ "document": { "path": path }, "heading": ["Drop"] }),
    )
    .await;
    assert!(!tool_is_error(&body), "delete section: {body}");

    let text = content_of(&client, addr, &jwt, path).await;
    assert!(text.contains("## Change"), "{text:?}");
    assert!(text.contains("new body"), "{text:?}");
    // The section's subsections go with its body.
    assert!(
        !text.contains("old body") && !text.contains("old sub"),
        "{text:?}"
    );
    assert!(
        !text.contains("## Drop") && !text.contains("dropped"),
        "{text:?}"
    );
    assert!(
        text.contains("## Keep") && text.contains("kept"),
        "{text:?}"
    );

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "replace_document_section",
        json!({ "document": { "path": path }, "heading": ["Nowhere"], "content": "x" }),
    )
    .await;
    assert!(tool_is_error(&body), "unknown heading: {body}");

    clean(&client, addr, &jwt, path).await;
}

// ---------------------------------------------------------------------------
// /rpc transport — the same procedures served as plain JSON-RPC (raw result)
// ---------------------------------------------------------------------------

/// `/rpc` returns the procedure's structured output directly as `result` — no
/// MCP `content`/`structuredContent`/`isError` envelope.
#[tokio::test]
#[ignore]
async fn rpc_whoami_returns_raw_result() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = rpc_call(&client, addr, &jwt, "whoami", json!({})).await;
    assert_eq!(body["jsonrpc"], "2.0");
    assert_eq!(body["result"]["email"], TEST_EMAIL);
    assert_eq!(body["result"]["name"], TEST_NAME);
    // Raw result — not wrapped in the MCP envelope.
    assert!(body["result"]["content"].is_null());
    assert!(body["result"]["structuredContent"].is_null());
}

/// A real data procedure (`get_document`) over `/rpc` returns its typed JSON directly.
#[tokio::test]
#[ignore]
async fn rpc_get_document_returns_document() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = rpc_call(
        &client,
        addr,
        &jwt,
        "get_document",
        json!({ "document": { "path": TEST_FS_DOC } }),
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
async fn rpc_get_document_missing_path_is_jsonrpc_error() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = rpc_call(
        &client,
        addr,
        &jwt,
        "get_document",
        json!({ "document": { "path": "/does-not-exist-rpc-xyz/file.md" } }),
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

    let body = rpc_call(&client, addr, &jwt, "get_document", json!({})).await;
    assert_eq!(body["error"]["code"], -32602);
}

#[tokio::test]
#[ignore]
async fn lock_flow_freezes_and_releases_a_document() {
    use pack_api::documents as api;

    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();
    let path = "/mcp-itest/lock-me.md";
    let doc = json!({ "path": path });
    clean(&client, addr, &jwt, path).await;

    // Create, then lock.
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        api::create::NAME,
        json!({"path": path, "content": "final"}),
    )
    .await;
    assert!(res["error"].is_null(), "create: {res}");
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        api::update::NAME,
        json!({"document": doc, "locked": true}),
    )
    .await;
    assert!(res["error"].is_null(), "lock: {res}");
    assert_eq!(res["result"]["locked"], true, "lock: {res}");

    // Every content edit, and removal, refuses while locked.
    for (name, params) in [
        (
            api::replace::NAME,
            json!({"document": doc, "content": "sneaky"}),
        ),
        (
            api::patch::NAME,
            json!({"document": doc, "find": "final", "replace": "sneaky"}),
        ),
        (
            api::insert::NAME,
            json!({"document": doc, "content": "sneaky", "position": "end"}),
        ),
        (api::rm::NAME, json!({"document": doc})),
    ] {
        let res = rpc_call(&client, addr, &jwt, name, params).await;
        assert!(
            res["error"]["message"]
                .as_str()
                .unwrap_or("")
                .contains("locked"),
            "{name} while locked: {res}"
        );
    }

    // A read reports the lock, and the content is what was locked.
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        api::get::NAME,
        json!({"document": doc}),
    )
    .await;
    assert_eq!(res["result"]["locked"], true, "get: {res}");
    assert_eq!(res["result"]["content"], "final", "get: {res}");

    // Unlock releases everything.
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        api::update::NAME,
        json!({"document": doc, "locked": false}),
    )
    .await;
    assert!(res["error"].is_null(), "unlock: {res}");
    assert_eq!(res["result"]["locked"], false, "unlock: {res}");
    let res = rpc_call(
        &client,
        addr,
        &jwt,
        api::replace::NAME,
        json!({"document": doc, "content": "v2"}),
    )
    .await;
    assert!(res["error"].is_null(), "replace after unlock: {res}");
    let res = rpc_call(&client, addr, &jwt, api::rm::NAME, json!({"document": doc})).await;
    assert!(res["error"].is_null(), "rm after unlock: {res}");
}

/// A folder takes tags but has no lock state.
#[tokio::test]
#[ignore]
async fn update_document_refuses_to_lock_a_folder() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::documents::update::NAME,
        json!({"document": {"path": TEST_FS_DIR}, "locked": true}),
    )
    .await;
    assert!(!res["error"].is_null(), "locking a folder: {res}");

    let res = rpc_call(
        &client,
        addr,
        &jwt,
        pack_api::documents::update::NAME,
        json!({"document": {"path": TEST_FS_DIR}, "tags": []}),
    )
    .await;
    assert!(res["error"].is_null(), "tagging a folder: {res}");
    assert_eq!(res["result"]["kind"], "folder");
}

/// Both search entry points take the same query shape.
#[tokio::test]
#[ignore]
async fn search_chunks_validates_like_search_documents() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(&client, addr, &jwt, "search_chunks", json!({})).await;
    assert_eq!(body["error"]["code"], -32602);

    let body = call_tool(&client, addr, &jwt, "search_chunks", json!({ "query": "" })).await;
    let payload = tool_text(&body);
    assert_eq!(payload["hits"].as_array().unwrap().len(), 0);
    assert_eq!(payload["match"], "any");

    let body = call_tool(
        &client,
        addr,
        &jwt,
        "search_chunks",
        json!({ "query": "x", "tags": ["definitely-not-a-real-tag-xyz"] }),
    )
    .await;
    assert_eq!(body["result"]["isError"], true, "{body}");
}

// ---------------------------------------------------------------------------
// Workspace procedures: the browser app's tree and document side views.
// ---------------------------------------------------------------------------

/// The tree lists a folder directly before its contents, and a tag filter
/// keeps only matching documents plus the folders that hold them.
#[tokio::test]
#[ignore]
async fn workspace_tree_orders_rows_and_honours_a_tag_filter() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    // Already there on a re-run, which is fine.
    let _ = rpc_call(
        &client,
        addr,
        &jwt,
        "create_tag",
        json!({ "name": "ws-tree-tag" }),
    )
    .await;

    for (path, tags) in [
        ("/ws-tree/a/inner.md", json!(["ws-tree-tag"])),
        ("/ws-tree/a.md", json!([])),
    ] {
        let _ = rpc_call(
            &client,
            addr,
            &jwt,
            "rm",
            json!({ "document": { "path": path } }),
        )
        .await;
        let created = rpc_call(
            &client,
            addr,
            &jwt,
            "create_document",
            json!({ "path": path, "content": "x", "tags": tags }),
        )
        .await;
        assert!(created["error"].is_null(), "create {path}: {created}");
    }

    let tree = rpc_call(&client, addr, &jwt, "get_tree", json!({})).await;
    let paths: Vec<&str> = tree["result"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["path"].as_str().unwrap())
        .filter(|p| p.starts_with("/ws-tree"))
        .collect();
    assert_eq!(
        paths,
        [
            "/ws-tree",
            "/ws-tree/a",
            "/ws-tree/a/inner.md",
            "/ws-tree/a.md"
        ]
    );

    let filtered = rpc_call(
        &client,
        addr,
        &jwt,
        "get_tree",
        json!({ "tags": ["ws-tree-tag", "no-such-tag"] }),
    )
    .await;
    let rows = filtered["result"]["rows"].as_array().unwrap();
    assert!(rows.iter().any(|r| r["path"] == "/ws-tree/a/inner.md"));
    assert!(rows
        .iter()
        .any(|r| r["path"] == "/ws-tree/a" && r["is_folder"] == true));
    assert!(!rows.iter().any(|r| r["path"] == "/ws-tree/a.md"));
    let applied = filtered["result"]["filter_tags"].as_array().unwrap();
    assert_eq!(applied.len(), 1, "the unknown tag is dropped: {applied:?}");
}

/// An edit is a version; restoring an older one brings its content back, and backlinks find the referencing document.
#[tokio::test]
#[ignore]
async fn workspace_versions_restore_and_backlinks() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    for path in ["/ws-doc/target.md", "/ws-doc/linker.md"] {
        let _ = rpc_call(
            &client,
            addr,
            &jwt,
            "rm",
            json!({ "document": { "path": path } }),
        )
        .await;
    }
    let target = rpc_call(
        &client,
        addr,
        &jwt,
        "create_document",
        json!({ "path": "/ws-doc/target.md", "content": "first" }),
    )
    .await;
    let target_id = target["result"]["id"].as_str().unwrap().to_string();
    // Creating records no version; each edit through the room does.
    for content in ["second\nline", "third"] {
        let replaced = rpc_call(
            &client,
            addr,
            &jwt,
            "replace_document_content",
            json!({ "document": { "id": target_id }, "content": content }),
        )
        .await;
        assert!(replaced["error"].is_null(), "{replaced}");
    }

    let listed = rpc_call(
        &client,
        addr,
        &jwt,
        "list_document_versions",
        json!({ "document": { "id": target_id } }),
    )
    .await;
    let versions = listed["result"]["versions"].as_array().unwrap().clone();
    assert!(versions.len() >= 2, "{listed}");
    assert!(
        versions[0]["seq"].as_i64() > versions[1]["seq"].as_i64(),
        "newest first"
    );
    let oldest = versions.last().unwrap()["id"].as_str().unwrap().to_string();

    let restored = rpc_call(
        &client,
        addr,
        &jwt,
        "restore_document_version",
        json!({ "version_id": oldest }),
    )
    .await;
    assert_eq!(
        restored["result"]["path"], "/ws-doc/target.md",
        "{restored}"
    );
    let now = rpc_call(
        &client,
        addr,
        &jwt,
        "get_document",
        json!({ "document": { "id": target_id } }),
    )
    .await;
    assert_eq!(now["result"]["content"], "second\nline");

    let missing = rpc_call(
        &client,
        addr,
        &jwt,
        "restore_document_version",
        json!({ "version_id": "00000000-0000-0000-0000-000000000001" }),
    )
    .await;
    assert_eq!(missing["error"]["code"], -32000);

    rpc_call(
        &client,
        addr,
        &jwt,
        "create_document",
        json!({ "path": "/ws-doc/linker.md", "content": format!("see [t](ref:doc:{target_id})") }),
    )
    .await;
    let backlinks = rpc_call(
        &client,
        addr,
        &jwt,
        "list_document_backlinks",
        json!({ "document": { "path": "/ws-doc/target.md" } }),
    )
    .await;
    assert_eq!(
        backlinks["result"]["backlinks"][0]["path"],
        "/ws-doc/linker.md"
    );

    let chunks = rpc_call(
        &client,
        addr,
        &jwt,
        "list_document_chunks",
        json!({ "document": { "path": "/ws-doc/target.md" } }),
    )
    .await;
    assert!(chunks["result"]["chunks"].is_array(), "{chunks}");
}

// --- Skills: MCP prompts and the discovery index ---

const USER_SKILL: &str = "---\nname: itest-picker\ndescription: Build a picker. Use when asked for one.\n---\n\n# itest-picker\n\nPick the thing.\n";

/// Every skill document `seed_skills` writes, by path: one served, and the
/// rest not (no frontmatter, no description, a name another one has first,
/// one named like the built-in `pack`, and one whose file name is the
/// extension alone).
fn skill_files() -> Vec<(&'static str, String)> {
    let skill = |name: &str| {
        format!("---\nname: {name}\ndescription: Does {name}.\n---\n\nBODY OF {name}\n")
    };
    vec![
        ("/mcp-itest/skills/picker.skill.md", USER_SKILL.to_string()),
        // The extension with nothing before it is not a skill.
        ("/mcp-itest/skills/.skill.md", skill("itest-nameless")),
        (
            "/mcp-itest/skills/plain.skill.md",
            "# no frontmatter\n".to_string(),
        ),
        (
            "/mcp-itest/skills/nodesc.skill.md",
            "---\nname: itest-nodesc\n---\n\nbody\n".to_string(),
        ),
        ("/mcp-itest/skills/zz-copy.skill.md", USER_SKILL.to_string()),
        ("/mcp-itest/skills/pack.skill.md", skill("pack")),
    ]
}

async fn seed_skills(db: &Database) {
    let email = Email::parse(TEST_EMAIL).expect("valid test email");
    let user_id = User::find_by_email(&email, db)
        .await
        .expect("find test user")
        .expect("test user exists")
        .id();
    for (path, content) in skill_files() {
        let path = FsPath::new(path).expect("valid path");
        FsNode::write(db, &path, Some(&content), user_id)
            .await
            .expect("seed skill");
    }
}

async fn mcp(client: &reqwest::Client, addr: SocketAddr, jwt: &str, body: Value) -> Value {
    post(client, addr, Some(jwt), body)
        .await
        .json()
        .await
        .expect("json")
}

#[tokio::test]
#[ignore]
async fn initialize_advertises_prompts() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = mcp(
        &client,
        addr,
        &jwt,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
    )
    .await;
    assert!(body["result"]["capabilities"]["prompts"].is_object());
}

#[tokio::test]
#[ignore]
async fn prompts_list_has_builtin_and_user_skills() {
    let (addr, secret) = spawn_app().await;
    seed_skills(&seeded_db().await).await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = mcp(
        &client,
        addr,
        &jwt,
        json!({"jsonrpc":"2.0","id":2,"method":"prompts/list"}),
    )
    .await;
    let prompts = body["result"]["prompts"].as_array().expect("prompts array");
    let names: Vec<&str> = prompts
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();

    assert!(
        names.contains(&"itest-picker"),
        "user skill missing: {names:?}"
    );
    assert_eq!(
        names.iter().filter(|n| **n == "pack").count(),
        1,
        "the built-in is listed once: {names:?}"
    );
    assert_eq!(
        names.iter().filter(|n| **n == "itest-picker").count(),
        1,
        "a name is one skill: {names:?}"
    );
    for hidden in ["itest-nameless", "itest-nodesc"] {
        assert!(!names.contains(&hidden), "{hidden} listed: {names:?}");
    }

    let picker = prompts
        .iter()
        .find(|p| p["name"] == "itest-picker")
        .unwrap();
    assert_eq!(
        picker["description"],
        "Build a picker. Use when asked for one."
    );
    let pack = prompts.iter().find(|p| p["name"] == "pack").unwrap();
    assert_ne!(pack["description"], "Does pack.");
}

#[tokio::test]
#[ignore]
async fn prompts_get_returns_the_instructions() {
    let (addr, secret) = spawn_app().await;
    seed_skills(&seeded_db().await).await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    // A user skill: the body alone, without the frontmatter.
    let body = mcp(
        &client,
        addr,
        &jwt,
        json!({"jsonrpc":"2.0","id":3,"method":"prompts/get","params":{"name":"itest-picker"}}),
    )
    .await;
    let messages = body["result"]["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["content"]["type"], "text");
    assert_eq!(
        messages[0]["content"]["text"],
        "# itest-picker\n\nPick the thing."
    );

    // A built-in wins over a user skill of the same name.
    let body = mcp(
        &client,
        addr,
        &jwt,
        json!({"jsonrpc":"2.0","id":4,"method":"prompts/get","params":{"name":"pack"}}),
    )
    .await;
    let text = body["result"]["messages"][0]["content"]["text"]
        .as_str()
        .expect("text");
    assert!(text.starts_with("# Using pack"), "got: {text:.60}");

    // Unknown, invalid and path-shaped names are all unknown prompts.
    for name in [
        "itest-nope",
        "itest-nameless",
        "itest-nodesc",
        "../itest-picker",
    ] {
        let body = mcp(
            &client,
            addr,
            &jwt,
            json!({"jsonrpc":"2.0","id":5,"method":"prompts/get","params":{"name":name}}),
        )
        .await;
        assert_eq!(body["error"]["code"], -32602, "{name}: {body}");
    }
}

#[tokio::test]
#[ignore]
async fn discovery_index_lists_builtin_skills_publicly() {
    use sha2::{Digest, Sha256};

    let (addr, _secret) = spawn_app().await;
    seed_skills(&seeded_db().await).await;
    // No session: the index and its files are public.
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    let resp = client
        .get(format!("{base}/.well-known/agent-skills/index.json"))
        .send()
        .await
        .expect("index");
    assert_eq!(resp.status(), 200);
    let index: Value = resp.json().await.expect("json");
    assert_eq!(
        index["$schema"],
        "https://schemas.agentskills.io/discovery/0.2.0/schema.json"
    );
    let skills = index["skills"].as_array().expect("skills");
    let names: Vec<&str> = skills.iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"pack"));
    assert!(
        !names.contains(&"itest-picker"),
        "a user's skill is never public: {names:?}"
    );

    // Every entry's digest is over the bytes its url serves.
    for skill in skills {
        assert_eq!(skill["type"], "skill-md");
        let url = skill["url"].as_str().unwrap();
        let resp = client
            .get(format!("{base}{url}"))
            .send()
            .await
            .expect("file");
        assert_eq!(resp.status(), 200);
        assert_eq!(
            resp.headers()["content-type"],
            "text/markdown; charset=utf-8"
        );
        let bytes = resp.bytes().await.expect("bytes");
        let hex: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(skill["digest"], format!("sha256:{hex}"));
    }

    // HEAD works on both, as the discovery draft requires.
    for path in [
        "/.well-known/agent-skills/index.json",
        "/.well-known/agent-skills/pack/SKILL.md",
    ] {
        let resp = client
            .head(format!("{base}{path}"))
            .send()
            .await
            .expect("head");
        assert_eq!(resp.status(), 200, "{path}");
    }

    // /skill.md is the same file; a user's skill and an unknown one are 404.
    let well_known = client
        .get(format!("{base}/.well-known/agent-skills/pack/SKILL.md"))
        .send()
        .await
        .expect("file")
        .text()
        .await
        .expect("text");
    let legacy = client
        .get(format!("{base}/skill.md"))
        .send()
        .await
        .expect("legacy")
        .text()
        .await
        .expect("text");
    assert_eq!(well_known, legacy);
    assert!(well_known.starts_with("---\nname: pack\n"));
    for missing in ["itest-picker", "itest-nope"] {
        let resp = client
            .get(format!(
                "{base}/.well-known/agent-skills/{missing}/SKILL.md"
            ))
            .send()
            .await
            .expect("missing");
        assert_eq!(resp.status(), 404, "{missing}");
    }
}

#[tokio::test]
#[ignore]
async fn dev_login_is_not_served_unless_asked_for() {
    // The suite runs with PACK_AUTH unset: Google only.
    let (addr, _secret) = spawn_app().await;
    let resp = reqwest::Client::new()
        .get(format!("http://{addr}/auth/dev/login"))
        .send()
        .await
        .expect("request");
    assert_eq!(resp.status(), 404);
}

#[tokio::test]
#[ignore]
async fn list_skills_gives_each_skills_state() {
    let (addr, secret) = spawn_app().await;
    seed_skills(&seeded_db().await).await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();

    let body = call_tool(&client, addr, &jwt, "list_skills", json!({})).await;
    let out = tool_text(&body);
    let skills = out["skills"].as_array().expect("skills");

    assert!(
        !skills.iter().any(|s| s["name"] == "itest-nameless"),
        "{out}"
    );

    let builtin = skills
        .iter()
        .find(|s| s["name"] == "pack" && s["source"] == "built_in")
        .expect("built-in pack");
    assert!(builtin["problem"].is_null());
    assert!(builtin["path"].is_null());
    assert!(
        skills
            .iter()
            .any(|s| s["name"] == "write-skill" && s["source"] == "built_in"),
        "{out}"
    );

    for (path, needle) in [
        ("/mcp-itest/skills/picker.skill.md", None),
        ("/mcp-itest/skills/plain.skill.md", Some("no frontmatter")),
        ("/mcp-itest/skills/nodesc.skill.md", Some("no description")),
        // The older document holds the name, whatever the paths.
        (
            "/mcp-itest/skills/zz-copy.skill.md",
            Some("/mcp-itest/skills/picker.skill.md already has this name"),
        ),
        ("/mcp-itest/skills/pack.skill.md", Some("built-in")),
    ] {
        let entry = skills
            .iter()
            .find(|s| s["path"] == path)
            .unwrap_or_else(|| panic!("{path} missing: {out}"));
        assert_eq!(entry["source"], "user", "{path}");
        match needle {
            Some(needle) => {
                let problem = entry["problem"].as_str().expect("problem");
                assert!(problem.contains(needle), "{path}: {problem}");
            }
            None => assert!(entry["problem"].is_null(), "{path}"),
        }
    }
}

#[tokio::test]
#[ignore]
async fn a_named_and_described_skill_document_is_served() {
    let (addr, secret) = spawn_app().await;
    let jwt = forge_jwt(&secret, TEST_EMAIL);
    let client = reqwest::Client::new();
    let path = "/mcp-itest/skills/from-notes.skill.md";
    let prompt_names = || async {
        let body = mcp(
            &client,
            addr,
            &jwt,
            json!({"jsonrpc":"2.0","id":2,"method":"prompts/list"}),
        )
        .await;
        body["result"]["prompts"]
            .as_array()
            .expect("prompts")
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };

    // Start over: an earlier run may have left the document.
    call_tool(
        &client,
        addr,
        &jwt,
        "rm",
        json!({"document": {"path": path}}),
    )
    .await;
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "create_document",
        json!({"path": path, "content": "# Notes\n\nDo this, then that.\n"}),
    )
    .await;
    assert_ne!(body["result"]["isError"], true, "{body}");

    // With no frontmatter it is not served.
    assert!(!prompt_names()
        .await
        .contains(&"itest-from-notes".to_string()));

    // Naming and describing it serves it, with the text it had.
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "set_skill",
        json!({"path": path, "name": "itest-from-notes", "description": "Use when: asked."}),
    )
    .await;
    let entry = tool_text(&body);
    assert!(entry["problem"].is_null(), "{body}");
    assert_eq!(entry["description"], "Use when: asked.");
    assert!(prompt_names()
        .await
        .contains(&"itest-from-notes".to_string()));
    let body = mcp(
        &client,
        addr,
        &jwt,
        json!({"jsonrpc":"2.0","id":3,"method":"prompts/get","params":{"name":"itest-from-notes"}}),
    )
    .await;
    assert_eq!(
        body["result"]["messages"][0]["content"]["text"],
        "# Notes\n\nDo this, then that."
    );

    // A newer document earlier by path does not take the name from it.
    let newer = "/mcp-itest/skills/a-newer.skill.md";
    call_tool(
        &client,
        addr,
        &jwt,
        "rm",
        json!({"document": {"path": newer}}),
    )
    .await;
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "create_document",
        json!({"path": newer, "content": "---\nname: itest-from-notes\ndescription: The newer one.\n---\n\nNEWER\n"}),
    )
    .await;
    assert_ne!(body["result"]["isError"], true, "{body}");
    let body = mcp(
        &client,
        addr,
        &jwt,
        json!({"jsonrpc":"2.0","id":3,"method":"prompts/get","params":{"name":"itest-from-notes"}}),
    )
    .await;
    assert_eq!(
        body["result"]["messages"][0]["content"]["text"],
        "# Notes\n\nDo this, then that."
    );

    // An agent writing the whole document, frontmatter and all, is enough.
    let written = "/mcp-itest/skills/written.skill.md";
    call_tool(
        &client,
        addr,
        &jwt,
        "rm",
        json!({"document": {"path": written}}),
    )
    .await;
    let body = call_tool(
        &client,
        addr,
        &jwt,
        "create_document",
        json!({"path": written, "content": "---\nname: itest-written\ndescription: Written whole.\n---\n\nSteps.\n"}),
    )
    .await;
    assert_ne!(body["result"]["isError"], true, "{body}");
    assert!(prompt_names().await.contains(&"itest-written".to_string()));

    // Refused: a name that is not one, and a document that is not a skill.
    for args in [
        json!({"path": path, "name": "Not A Name"}),
        json!({"path": "/mcp-itest/elsewhere.md", "name": "itest-elsewhere"}),
    ] {
        let body = call_tool(&client, addr, &jwt, "set_skill", args).await;
        assert!(
            body["error"].is_object() || body["result"]["isError"] == true,
            "{body}"
        );
    }
}
