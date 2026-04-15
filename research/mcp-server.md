# MCP server — starting infra (hello-world)

Owner: `mcp` worker. Status: draft spec, Phase 0.

## Why

Expose Pack as an MCP server so any MCP-capable client (Claude desktop, Claude Code, etc.) can call into it. Phase 0 is deliberately a hello-world: one tool, one transport, reuse the existing session cookie. Nothing else.

## Scope (Phase 0)

- Endpoint: `POST /mcp`
- Transport: plain JSON-RPC 2.0 over HTTP request/response (no streamable HTTP, no SSE transport — those are Phase 1+).
- Auth: existing `RequireUser` extractor on the route. Whatever MCP client the user points at `/mcp` must carry the `session` cookie set by Google OAuth.
- Methods implemented: `initialize`, `tools/list`, `tools/call`.
- Tools: one tool, `ping`, echoing the caller's email.

Out of scope for Phase 0: tool registry trait, resources, prompts, sampling, server-initiated messages, stdio transport, OAuth scopes for third-party MCP clients, token-based (non-cookie) auth.

## Where it lives

```
crates/app/src/http/mcp/
├── mod.rs          # pub fn router() -> Router<AppState>; JSON-RPC envelope types
└── handler.rs      # POST /mcp handler — matches method, dispatches to initialize/list/call
```

Mount in `crates/app/src/http/mod.rs` alongside `auth`, `sse`, etc.:

```rust
.nest("/mcp", mcp::router())
```

## JSON-RPC shape

All requests are POSTs to `/mcp` with body:

```json
{ "jsonrpc": "2.0", "id": 1, "method": "<name>", "params": { ... } }
```

Responses:

```json
{ "jsonrpc": "2.0", "id": 1, "result": { ... } }
// or
{ "jsonrpc": "2.0", "id": 1, "error": { "code": -32601, "message": "method not found" } }
```

We can get away with `serde_json::Value` for `params`/`result` in Phase 0 — no need for typed dispatch yet.

## Method behavior

### `initialize`
Return server info + declared capabilities. Minimal shape:

```json
{
  "protocolVersion": "2024-11-05",
  "serverInfo": { "name": "pack", "version": "<CARGO_PKG_VERSION>" },
  "capabilities": { "tools": {} }
}
```

### `tools/list`
Return the one tool:

```json
{
  "tools": [
    {
      "name": "ping",
      "description": "Returns pong and the authenticated user email.",
      "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
    }
  ]
}
```

### `tools/call`
If `params.name == "ping"`, return:

```json
{
  "content": [
    { "type": "text", "text": "pong — <user email>" }
  ],
  "isError": false
}
```

Any other name → JSON-RPC error `-32602` (invalid params).

## Auth wiring

The handler signature is simply:

```rust
pub async fn handler(
    RequireUser(user): RequireUser,
    Json(req): Json<JsonRpcRequest>,
) -> Json<JsonRpcResponse> { ... }
```

`RequireUser` already redirects if the cookie is missing/invalid — for an MCP client that's effectively a 302 to the login page, which is fine for Phase 0 (the user logs in in their browser first; the MCP client reuses the cookie). Phase 1 can add a token-based path.

## Phase 1 — Streamable HTTP transport

The MCP spec (`2024-11-05` onward) defines **Streamable HTTP** as the preferred remote transport. It's one URL that accepts both:

- `POST /mcp` — client → server JSON-RPC requests (as today), but the response may be either:
  - `application/json` — single-shot response, same as Phase 0.
  - `text/event-stream` — server streams zero or more JSON-RPC *notifications* (e.g. progress) then a final *response* frame, on one SSE stream scoped to that request.
- `GET /mcp` — client opens a long-lived SSE stream for *server-initiated* messages (sampling requests, resource-updated notifications, log messages). This stream is scoped by session.

### Session identity

- On the first `initialize` response, the server sets a header `Mcp-Session-Id: <uuid>`.
- Subsequent client requests must echo that header. The server uses it to route:
  - server → client SSE frames to the right GET stream
  - progress notifications to the right POST stream
- A session dies when the client sends `DELETE /mcp` with the session id, or idles past a TTL (~30min).

### Wiring

Two new bits to build:

1. **Per-session broadcast** — store `HashMap<SessionId, tokio::sync::broadcast::Sender<Frame>>` in `AppState` (or a dedicated `McpSessions` struct). Already have a similar pattern in `events::EventBus`; model on it.
2. **SSE serialisation** — axum's `Sse<Stream<Event>>` handles the wire format. One handler returns either `Json(...)` or `Sse(...)` based on whether the tool call opts into streaming.

Defer until we have a tool that actually benefits from streaming (e.g. chunker's search with incremental results, a long-running doc summarise). Until then Phase 0's single-shot POST is spec-compliant — clients that send `Accept: application/json` get JSON, clients that send `Accept: text/event-stream` get the same response wrapped in a single SSE frame + terminator. Adding the `text/event-stream` branch is ~30 LOC.

## Phase 2 — Tool registry

Replace the hardcoded `match name { "ping" => ... }` with a trait:

```rust
#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn input_schema(&self) -> Value;
    async fn call(&self, user: &User, args: &Value, ctx: &ToolCtx) -> Result<ToolResult, ToolError>;
}

pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
}
```

`ToolCtx` carries shared state (pg-fs, embedder, resolver) — whatever tools need. Registered at app boot:

```rust
let tools = ToolRegistry::builder()
    .with(PingTool)
    .with(SearchMemoryTool::new(chunker_client))   // when chunker lands
    .with(ResolveRefTool::new(resolver_client))    // when resolver lands
    .build();
```

Store `Arc<ToolRegistry>` in `AppState`, inject into the handler. Keeps feature workers from needing to touch the MCP handler itself — they provide a `Tool` impl from their crate, integration just adds it to the builder.

### Candidate tools per worker

| Worker    | Tool                  | Purpose                                                         |
|-----------|-----------------------|-----------------------------------------------------------------|
| chunker   | `search_memory`       | Semantic search over `document_chunk`, returns top-k excerpts   |
| tagger    | `list_tags`           | Enumerate the tag ontology (for client autocomplete)            |
| tagger    | `search_by_tag`       | Filter chunks by tag set                                        |
| resolver  | `resolve_ref`         | Look up a `ref:<entity>:<uuid>` → `{ display, href, preview }`  |
| pg-fs     | `read_file` / `ls`    | Expose pg-fs read ops (mirror existing `/files` handlers)       |

Each worker files a separate task when their upstream is ready; no central coordination needed beyond the registry builder call.

## Phase 3 — Resources & prompts

Once the tool registry exists, adding `resources/list` + `resources/read` + `prompts/list` is mostly a second registry with the same shape. Resources map 1:1 onto pg-fs paths:

- `resources/list` → `pgfs.ls("/")` recursively, paginated.
- `resources/read` with `uri = "pgfs:///path/to/doc.md"` → `pgfs.cat(path)`.
- `prompts/list` → pg-fs documents under a reserved prefix (e.g. `/prompts/`), fronted by a small YAML-frontmatter parser for parameter schemas.

Worth holding until the tool registry is in — otherwise we double the surface area that needs refactoring when the registry lands.

## Phase 4 — Non-cookie auth for third-party MCP clients

Cookie-based auth assumes the MCP client runs in a browser-ish environment that holds session cookies. Desktop MCP clients (Claude desktop, `mcp-cli`) don't. Two options:

### Option A — Personal Access Tokens
- New `personal_access_token` table: `{ id, user_id, name, token_hash, created_at, last_used_at, revoked_at }`.
- New `/settings/tokens` page: create/revoke tokens, token shown once.
- Extractor: `RequireUserOrToken` — tries cookie first, falls back to `Authorization: Bearer <token>`, looks up by hash, returns the owning `User`.
- Swap `RequireUser` → `RequireUserOrToken` in the MCP handler.

### Option B — OAuth 2.1 dynamic client registration (what the MCP spec calls for)
- Implement `/.well-known/oauth-protected-resource` + authorization-server discovery.
- Add `/oauth/register`, `/oauth/authorize`, `/oauth/token` endpoints.
- The existing Google OAuth becomes the *identity provider* behind Pack's own authorization server.

Option A is a day. Option B is a week-plus and requires deciding whether Pack is an OAuth authorization server (it isn't today). Start with A; revisit B only if a real third-party MCP client wants to integrate without going through the manual-token dance.

## Testing plan

- Unit tests on the pure-function layer (shape of `initialize`, `tools/list`, `tools/call`) — already landed in Phase 0.
- Integration test that boots the app, forges a session cookie, POSTs `initialize` + `tools/list` + `tools/call ping`, asserts the JSON-RPC envelope round-trips cleanly. Model on existing Playwright e2e auth flow (see `reference_playwright_auth` memory).
- Manual verification via `curl`:

  ```bash
  # after logging in via browser, copy the session cookie
  curl -s http://localhost:8080/mcp \
    -H "cookie: session=<jwt>" \
    -H "content-type: application/json" \
    -d '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"ping"}}' \
    | jq
  ```

  Expected:

  ```json
  { "jsonrpc": "2.0", "id": 1, "result": { "content": [ { "type": "text", "text": "pong — <email>" } ], "isError": false } }
  ```
