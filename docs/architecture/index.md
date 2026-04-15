# Architecture

A quick tour of the runtime pieces and how they fit.

## Binaries

- **`pack-app`** — the only production binary. Hosts the HTTP server, task worker, event bus, and MCP endpoint in one process.
- **`seed`** — developer tool. `cargo run --bin seed`. Idempotent sample data.

## Crates

- **`pack-core`** — the domain. Database connection + migrations, the `fs_node` / `document_chunk` / `document_version` / `tag` / `chat_*` models, the `PgFs` filesystem API, the refs parser, the tags validator, embedding clients. No HTTP. No async runtime wiring.
- **`pack-app`** — the process. Axum router, Askama templates, Apalis worker, EventBus, auth, MCP server. Depends on `pack-core`.
- **`pack-crdt`** — a small CRDT implementation for collaborative editing in the Milkdown editor pane. Standalone.

## Services

Everything long-running implements `runtime::Service`:

```rust
pub trait Service {
    fn name(&self) -> &'static str;
    async fn run(self, state: AppState, shutdown_rx: ShutdownHandle) -> anyhow::Result<()>;
}
```

`main.rs` constructs `AppState`, instantiates each service, and spawns them. A single shutdown broadcast coordinates graceful exit — every service listens for `shutdown_rx`, drains, and returns.

Current services:

- **`HttpServer`** — Axum router, bound to `LISTEN_ADDRESS`.
- **`TaskWorker`** — Apalis worker. Pulls jobs from the Postgres-backed queue and executes them. See `tasks/`.
- **`McpServer`** — MCP JSON-RPC endpoint (wired into the HTTP router under `/mcp`; reuses the HTTP server's bind).

The trait exists so tests can spin a subset of services and so future long-running pieces (e.g. a scheduled sweeper) plug in without special-casing.

## AppState

The shared handle passed to every handler and service:

- `database: Database` — the sqlx pool.
- `fs: PgFs` — the filesystem wrapper.
- `tasks: TaskProducer` — enqueue side of the Apalis client.
- `events: EventBus` — broadcast channel for SSE.
- `config: Config` — parsed env.

`AppState` is cheap to clone — everything inside is `Arc`-shaped.

## Tasks

Apalis 1.0-rc.7, Postgres-backed. Background jobs under `crates/app/src/tasks/`, domain-scoped: `tasks/chunk_embed/`, `tasks/thread_title/`, etc.

Pattern per task:

- **`TaskProducer`** method on `AppState.tasks` — the enqueue side. Called from handlers.
- **Task struct** — the payload; serde-serialized.
- **Handler function** — consumes the payload, uses `state` to do real work.

The worker deduplicates by job key where appropriate (e.g. `ChunkAndEmbedTask` coalesces burst saves). See [chunking-and-embeddings.md](../concepts/chunking-and-embeddings.md).

## Events

`EventBus` is a tokio broadcast channel carrying `Event` enum values. Each event has a scope (`User(Uuid)` or `Broadcast`) and a payload.

- **Producers** — tasks and handlers emit events when interesting state changes (a chunk embed finished, a thread got a title).
- **Consumers** — the SSE endpoint filters by scope and streams to the right user's open tabs. Nothing else consumes events today, but a future log or audit sink would just subscribe.

Events are ephemeral. They're not a replacement for persisted state — they're *notifications that persisted state changed*.

## HTTP shape

- **HTML routes** — server-rendered Askama templates. HTMX on the client for interactivity; no SPA, no JSON API.
- **Handler organization** — `src/http/html/<domain>/{views,actions}/<name>.rs`, one file per handler, each exports `pub async fn handler(...)`.
- **SSE** — `/_events`, scoped by session.
- **MCP** — `/mcp`, JSON-RPC.
- **Auth** — Google OAuth. Session JWTs signed with `SERVICE_SECRET`. `RequireUser` extractor for authenticated handlers.

## Editor

The Milkdown editor (in `static/editor.js`) drives saves via `PUT /files/save/*path`. For collaborative editing, it also syncs a CRDT state via `GET/PUT /files/sync/:node_id`. CRDT and autosave are independent — autosave is the authoritative persistence path; CRDT is for not clobbering a live multi-tab edit.

## Why this shape

- **One process** — no cross-process RPC. HTTP, worker, MCP, all hit the same `Database` and `EventBus`.
- **One database** — truth is in Postgres. Tests can snapshot a DB; local dev uses a per-branch DB.
- **One renderer** — HTML on the server. No client-side routing, no hydration mismatches, no "the SPA and the backend disagree about state".

The point isn't minimalism for its own sake — it's that the domain (one user, one KB, one agent surface) doesn't want distribution. Collapse everything until it gets in the way.
