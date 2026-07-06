# Project Guide

Pack — Rust/Axum web server with PostgreSQL (pgvector), pg-fs, HTMX + WASM islands, struct-patch models, and Apalis background tasks. Config/secrets flow through `confit.toml` (confit CLI).

## Quick Reference

```bash
cargo build                    # Build (native crates; wasm excluded)
cargo test                     # Test
cargo clippy -- -D warnings    # Lint (warnings are errors)
cargo fmt -- --check           # Format check
make dev                       # Creates DB (podman/pgvector :5434) and starts server
make wasm                      # Build browser islands → crates/app/static/wasm/
make db-setup                  # Create branch DB, migrate, seed
make db-reset                  # Drop and recreate
make db-info                   # Show current DB info
cargo run --bin seed           # Seed the database
```

## Project Structure

```
confit.toml           # Central config: project, vaults, credentials, runtime
bin/                  # confit-based wrappers: config, db.sh, postgres, kamal, iac, ssh, tfc, bootstrap, deploy

crates/core/src/      # pack-core — models + domain logic
├── database/         # Pool + migrations; models/ (FsNode, TagDefinition, Profile, ApiKey, User, …); types/ (FsPath, …)
├── tags/             # Tag parsing + validation (namespace:value shapes)
├── refs/             # ref:doc:<uuid> resolution + search registries
└── ai/               # Embedding-adjacent core helpers

crates/api/src/       # pack-api — shared JSON wire shapes (server + CLI + wasm)

crates/app/src/       # pack-app — the server
├── main.rs           # Entry point: config, tracing, service spawning
├── state.rs          # AppState (Database, EventBus, TaskProducer, McpServer, ProcedureRegistry)
├── runtime/          # Service trait + ShutdownHandle
├── http/
│   ├── auth/         # Google OAuth, device-code flow, session/ApiKey extractors (RequireUser, Caller)
│   ├── procedures/   # Transport-neutral ops (fs_*, search, tags) — served via /rpc and /mcp
│   ├── mcp/          # MCP server (opt-in catalogue over procedures)
│   ├── rpc.rs        # Raw JSON-RPC transport over all procedures
│   ├── html/         # HTMX page handlers (files/, search/, settings/, tags/, admin/, palette/, …)
│   ├── sse/          # Server-sent events
│   └── health/       # Liveness, readiness, version
├── chat/             # SUNSET chat backend (kept, unrouted; workers unregistered)
├── tasks/            # Apalis: chunk_embed, chunk_cleanup, keepalive (+ sunset chat tasks)
├── sync/             # CRDT document sync
└── events/           # EventBus (broadcast channel for SSE)

crates/app/wasm/      # pack-wasm — Yew islands (TagPicker/TagEditor/TagFilter) → static/wasm
crates/app/templates/ # askama templates (layouts/, pages/, partials/)
crates/cli/src/       # pack CLI (JSON-RPC client over /rpc)
crates/crdt/          # CRDT primitives
```

## Documentation

- `docs/PATTERNS.md` — Coding conventions and architectural patterns
- `docs/development/FRONTEND.md` — Web-app posture: askama/htmx shell + WASM islands, `make wasm`
- `docs/SUCCESS_CRITERIA.md` — CI checks and quality gates
- `docs/CONTRIBUTING.md` — Contribution guide

## Key Patterns

- **`runtime::Service`** — implement `run(state, shutdown_rx)`, get `spawn()` for free.
- **Models** — private fields with getters. `struct-patch` generates Patch types for partial updates. Soft-delete via `archived_at` — never hard-delete.
- **Procedures** — one typed `params -> result` op per struct in `http/procedures/`; wire shapes in `pack-api`; served over `/rpc` (all) and `/mcp` (catalogue). New agent/browser capability = new procedure, not a bespoke endpoint.
- **Handlers** — one file per handler, each exports `pub async fn handler(...)`. Organized under `views/` and `actions/`.
- **Tags** — junction-normalized (`fs_node_tag`), read through the `fs_node_with_tags` view (`tags` = own, `effective_tags` = own + inherited from ancestor folders). Namespaces are `name:` prefixes, derived not stored.
- **Events** — scoped (`User(Uuid)` or `Broadcast`), two-level serde tagging. SSE filters by scope.
- **Tasks** — `TaskProducer` (client in AppState) + `TaskWorker` (Service impl). Domain-scoped under `tasks/`.
- **pg-fs** — `FsNode` in `pack-core` provides write/cat/ls/mkdir/rm/mv/stat/resolve/set_tags, all scoped by `user_id`.
- **Branch DBs** — `bin/db.sh` derives the PostgreSQL database name from the git branch; one shared podman container on :5434.

## Constraints

1. All CI checks must pass before merging (build, test, clippy, fmt).
2. Follow existing patterns — match style of existing code.
3. UUIDs throughout — no string IDs.
4. PostgreSQL for all storage — no SQLite.

## Do Not

- Push to main directly — create a PR
- Skip clippy warnings — fix them
- Add debug code (`println!`, `dbg!`) to commits
- Use `#[allow(dead_code)]` — remove unused code instead
- Create documentation files unless explicitly asked
