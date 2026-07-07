//! `/rpc` — plain JSON-RPC 2.0 transport over the procedure registry.
//!
//! Dispatches `method` directly to a procedure and returns its structured
//! result as the JSON-RPC `result` (no MCP envelope). The MCP transport in
//! `http::mcp` is the other surface over the same procedures.

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};

use crate::server::http::auth::Caller;
use crate::server::http::mcp::{JsonRpcRequest, JsonRpcResponse};
use crate::server::procedures::Ctx;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/", post(handler))
}

async fn handler(
    State(state): State<AppState>,
    Caller { user, api_key }: Caller,
    Json(req): Json<JsonRpcRequest>,
) -> Json<JsonRpcResponse> {
    let id = req.id.clone();
    let ctx = Ctx {
        user: &user,
        state: &state,
        api_key: api_key.as_ref(),
    };

    let response = match state.procedures.get(&req.method) {
        Some(procedure) => match procedure.invoke(&ctx, req.params).await {
            Ok(result) => JsonRpcResponse::ok(id, result),
            Err(e) => JsonRpcResponse::err(id, e.code(), e.to_string()),
        },
        None => JsonRpcResponse::err(id, -32601, format!("method not found: {}", req.method)),
    };
    Json(response)
}
