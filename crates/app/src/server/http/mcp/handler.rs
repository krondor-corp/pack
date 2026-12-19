use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use super::{JsonRpcRequest, JsonRpcResponse, McpServer};
use crate::auth::User;
use crate::server::http::auth::Caller;
use crate::server::procedures::Ctx;
use crate::skills::Skill;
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
        // Skills as prompts: clients list them as slash commands.
        "prompts/list" => match prompts_list(&state, &user).await {
            Ok(result) => JsonRpcResponse::ok(id, result),
            Err((code, message)) => JsonRpcResponse::err(id, code, message),
        },
        "prompts/get" => match prompts_get(&req.params, &state, &user).await {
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
        "capabilities": { "tools": {}, "prompts": {} },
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

/// Every skill the caller has, built-in and their own, as a prompt.
async fn prompts_list(state: &AppState, user: &User) -> Result<Value, (i32, String)> {
    let skills = Skill::for_user(&state.database, user.id())
        .await
        .map_err(|e| (-32603, format!("internal: {e}")))?;
    let prompts: Vec<Value> = skills
        .iter()
        .map(|skill| json!({ "name": skill.name(), "description": skill.description() }))
        .collect();
    Ok(json!({ "prompts": prompts }))
}

/// One skill as a prompt. It takes no arguments and is the instructions
/// alone, as one user message: the person says what they want in the
/// conversation.
async fn prompts_get(
    params: &Value,
    state: &AppState,
    user: &User,
) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "missing prompt name".to_string()))?;
    let skill = Skill::find(&state.database, user.id(), name)
        .await
        .map_err(|e| (-32603, format!("internal: {e}")))?
        .ok_or_else(|| (-32602, format!("unknown prompt: {name}")))?;

    Ok(json!({
        "description": skill.description(),
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": skill.body() },
        }],
    }))
}
