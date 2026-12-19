# Architecture

The runtime pieces and how they fit. The crate layout itself is in
`CLAUDE.md` (and discoverable by reading `crates/`); this doc covers the
non-obvious: the process model and the seams between the pieces.

## One process, subject modules

`pack-app` is the only production binary: HTTP server, task worker, event
bus, and MCP endpoint in one process, one crate. Inside it, code is organized
by **subject** (`fs/`, `profiles/`, `auth/`, `ai_ml/`) — each subject owns
its models, queries, and domain logic. The delivery layer (`server/`) depends
on subjects; **subjects never import `server/`**.

Two crates sit beside it:

- **`pack-api`** — shared wire shapes for the procedure surface (`/rpc` +
  `/mcp`). Compiles to wasm32, so the browser islands and the CLI use the
  exact types the server serves. The input struct *is* the method: each
  implements `Method` (`const NAME`, `type Output`).
- **`pack-wasm`** (`crates/app/wasm`) — two halves split by the `islands`
  feature: a `crdt` module (yrs wrapper) the server links natively for
  document sync, and the Yew islands compiled to the browser bundle. See
  [ui/](../ui/index.md).

## Services

Everything long-running implements `runtime::Service`
(`crates/app/src/runtime/`):

```rust
#[async_trait::async_trait]
pub trait Service: Send + 'static {
    type State: Clone + Send + Sync + 'static;
    async fn run(state: Self::State, shutdown_rx: watch::Receiver<()>);
    // spawn() provided for free
}
```

`main.rs` constructs `AppState`, spawns each service with a clone of the
shutdown receiver, and `ShutdownHandle::wait()` blocks until SIGINT/SIGTERM,
then gives services 30 seconds to drain. Each service owns its own cleanup —
select on `shutdown_rx.changed()`.

Current services: **`HttpServer`** (axum router, bound to `LISTEN_ADDRESS`),
**`IndexDrainService`** and **`ChunkCleanupService`** (timers, see Tasks). The MCP
server is not a separate service — it's a route on the HTTP router backed by
the procedure registry in AppState.

## AppState

The shared handle passed to every handler and service — cheap to clone,
everything inside is Arc-shaped. The load-bearing members:

- `database: Database` — the sqlx pool; all pg-fs operations hang off it.
- `events: EventBus` — broadcast channel; the SSE route is its only consumer
  today.
- `sync: DocSyncManager` — CRDT rooms + the persist loop.
- `ai: Ai` — the embeddings handle ([ai_ml](../product/chunking-and-embeddings.md)).
- `procedures: ProcedureRegistry` / `mcp: McpServer` — one registry, two
  transports; the MCP catalogue is the opt-in subset listed in `state.rs`.
- `refs` / `ref_search` — ref resolution + search registries
  ([tags and refs](../product/tags-and-refs.md)).

## Tasks

Background work lives under `crates/app/src/tasks/` as `runtime::Service`
implementations on a tokio interval. There is no job queue.

- `index_drain` — every 10 seconds, brings documents in the index backlogs up
  to date ([chunking and embeddings](../product/chunking-and-embeddings.md)).
- `chunk_cleanup` — hourly, purges archived chunks and old versions past
  their retention.

Work is found by querying state, never by enqueueing: a write path changes a
row and a timer notices. A restart loses nothing, because whatever was pending
still is.

## Events

`EventBus` is a tokio broadcast channel. Every event is scoped —
`Scope::User(Uuid)` or `Scope::Broadcast` — and the SSE route (`/_events`)
filters by the session's user. Two-level serde tagging
(`AppEvent::Doc(DocEvent)`), one file per event area under `events/`.

Events are ephemeral notifications that persisted state changed — never a
substitute for the persisted state itself. Subjects and tasks publish;
`server/sse` delivers.

## HTTP shape

- **HTML routes** — server-rendered askama + htmx swaps, WASM islands for the
  rich widgets. No SPA. See [ui/](../ui/index.md).
- **Procedures** — transport-neutral typed ops under `server/procedures/`,
  served raw over `POST /rpc` and as an MCP tool catalogue over `POST /mcp`.
  New agent/browser capability = new procedure, not a bespoke endpoint. See
  [agents and MCP](../product/agents-and-mcp.md).
- **Auth** — login providers from `PACK_AUTH` (Google OAuth; `dev-trust`
  in `dev-login` builds, local only); session JWT (`SERVICE_SECRET`) for the browser,
  bearer API keys for agents/CLI. `RequireUser` on HTML routes; `Caller`
  (user + optional API key) on `/rpc` and `/mcp`. API transports return
  status codes, never login redirects.
- **SSE** — `/_events`, scoped by session.

## Editor and sync

The editor saves by sending CRDT updates to `PUT /_sync/:node_id`, the
document's live room, backed by the shared `crdt` module (same yrs code on
both ends); the room's persist loop writes content and versions. Agents'
edits go through the same room, so an open editor and an agent see each
other and a multi-tab edit isn't clobbered; documents
also carry `locked_at` — a locked document refuses writes, edits, CRDT
updates, restores, and deletion end to end.

## Why this shape

- **One process** — no cross-process RPC. HTTP, worker, MCP all hit the same
  `Database` and `EventBus`.
- **One database** — truth is in Postgres. Local dev isolates worktrees by
  branch-derived database name, not by separate infrastructure.
- **One renderer** — HTML on the server; islands only where a widget is
  genuinely stateful.

The point isn't minimalism for its own sake — the domain (one user, one KB,
one agent surface) doesn't want distribution. Collapse everything until it
gets in the way.
