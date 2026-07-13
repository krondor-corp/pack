use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use super::{JsonRpcRequest, JsonRpcResponse, McpServer};
use crate::server::http::auth::Caller;
use crate::server::procedures::Ctx;
use crate::state::AppState;

const PROTOCOL_VERSION: &str = "2025-06-18";
const SERVER_NAME: &str = "pack";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

pub async fn handler(
    State(state): State<AppState>,
    Caller { user, api_key }: Caller,
    Json(req): Json<JsonRpcRequest>,
) -> Json<JsonRpcResponse> {
    let id = req.id.clone();
    let response = match req.method.as_str() {
        "initialize" => JsonRpcResponse::ok(id, initialize()),
        "tools/list" => JsonRpcResponse::ok(id, json!({ "tools": state.mcp.list() })),
        "tools/call" => {
            let ctx = Ctx {
                user: &user,
                state: &state,
                api_key: api_key.as_ref(),
            };
            match tools_call(&req.params, &ctx, &state.mcp).await {
                Ok(result) => JsonRpcResponse::ok(id, result),
                Err((code, message)) => JsonRpcResponse::err(id, code, message),
            }
        }
        _ => JsonRpcResponse::err(id, -32601, format!("method not found: {}", req.method)),
    };
    Json(response)
}

fn initialize() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "serverInfo": { "name": SERVER_NAME, "version": SERVER_VERSION },
        "capabilities": { "tools": {} },
    })
}

async fn tools_call(
    params: &Value,
    ctx: &Ctx<'_>,
    mcp: &McpServer,
) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "missing tool name".to_string()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    mcp.call(name, ctx, args).await
}
