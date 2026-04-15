use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use super::{JsonRpcRequest, JsonRpcResponse};
use crate::http::auth::RequireUser;
use crate::state::AppState;

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "pack";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

pub async fn handler(
    State(state): State<AppState>,
    RequireUser(user): RequireUser,
    Json(req): Json<JsonRpcRequest>,
) -> Json<JsonRpcResponse> {
    let id = req.id.clone();
    let response = match req.method.as_str() {
        "initialize" => JsonRpcResponse::ok(id, initialize()),
        "tools/list" => JsonRpcResponse::ok(id, json!({ "tools": state.tools.list() })),
        "tools/call" => match tools_call(&req.params, &user, &state).await {
            Ok(result) => JsonRpcResponse::ok(id, result),
            Err((code, message)) => JsonRpcResponse::err(id, code, message),
        },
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
    user: &crate::database::models::User,
    state: &AppState,
) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "missing tool name".to_string()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    state
        .tools
        .call(name, user, &args, state)
        .await
        .map_err(|e| (e.code(), e.to_string()))
}
