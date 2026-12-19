# Project Guide

Pack — Rust/Axum web server with PostgreSQL (pgvector), pg-fs, a Yew/WASM workspace app in an HTMX shell, struct-patch models, and timer-driven background services. Local config/secrets flow through `confit.toml` (confit CLI); infrastructure and deploys live in krondor's infrastructure repo, not here.

## Quick Reference

```bash
cargo build                    # Build (native crates; wasm excluded)
cargo test                     # Test
cargo clippy -- -D warnings    # Lint (warnings are errors)
cargo fmt -- --check           # Format check
make dev                       # DB + app + site (ports from bin/config; see docs/dx/dev-ports.md)
make wasm                      # Build the browser app → crates/app/static/wasm/
make db-setup                  # Create branch DB, migrate, seed
make db-reset                  # Drop and recreate
make db-info                   # Show current DB info
cargo run --bin seed           # Seed the database
```

## Project Structure

Subject-organized single app crate: each subject module owns its models,
queries live with their model files, and domain logic. Subject modules must not
import `server/` — delivery depends on subjects, never the reverse.

```
confit.toml           # Local dev config: project, stage secrets, runtime, ports
bin/                  # confit-based wrappers: config, db.sh, postgres

crates/api/src/       # pack-api — shared JSON wire shapes (server + CLI + wasm)

crates/app/           # pack-app — the whole application
├── migrations/       # SQL migrations (forward-only, globally ordered)
├── src/
│   ├── fs/           # THE knowledge-base subject
│   │   ├── node.rs   #   FsNode + ops (write/ls/mkdir/rm/mv/stat/resolve/set_tags) over a (parent_id, name) tree
│   │   ├── path.rs   #   FsPath
│   │   ├── tags/     #   Tag parse/validate + TagDefinition (definition.rs)
│   │   ├── document/ #   Document typestate + chunk.rs + chunking.rs + version.rs
│   │   ├── index.rs  #   Indexer: source-version backlogs, text step, vector step
│   │   ├── search.rs #   Semantic search over chunks (consumes ai_ml)
│   │   ├── refs/     #   ref:doc:<uuid> resolution + search registries
│   │   └── sync/     #   CRDT rooms + persist loop
│   ├── profiles/     # Tag bundles attached to API keys (write-stamp)
│   ├── skills/       # Agent skills: built-in (repo `skills/`, compiled in) + user (`*.skill.md` documents)
│   ├── auth/         # User + ApiKey models (boundary wiring lives in server/auth)
│   ├── ai_ml/        # AI/ML infra: Ai handle + embeddings/providers/voyage
│   ├── db/           # Postgres pool + migrate
│   ├── server/       # Delivery layer
│   │   ├── http/     #   HTTP entrypoints
│   │   │   ├── auth/   #   Extractors (RequireUser, Caller), Google OAuth, device flow
│   │   │   ├── html/   #   Page handlers: files/ (workspace shell + /_sync), HTMX pages (settings/, tags/, admin/), palette/, …
│   │   │   ├── mcp/    #   MCP server (opt-in catalogue over procedures; skills as prompts)
│   │   │   ├── skills/ #   /.well-known/agent-skills: discovery index over built-in skills
│   │   │   ├── rpc.rs  #   Raw JSON-RPC transport over all procedures
│   │   │   └── health/ #   Liveness, readiness, version
│   │   ├── sse/      #   SSE route (streams crate::events)
│   │   └── procedures/ # Transport-neutral ops (documents, search, tags) — served via /rpc and /mcp
│   ├── events/       # EventBus + event types (subjects publish; server/sse delivers)
│   ├── tasks/        # Timer services: index_drain, chunk_cleanup
│   ├── runtime/      # Service trait + ShutdownHandle
│   ├── state.rs      # AppState (Database, EventBus, McpServer, ProcedureRegistry)
│   └── main.rs       # Entry point: config, tracing, service spawning
├── templates/        # askama templates (layouts/, pages/, partials/)
├── static/           # JS/CSS + wasm/ bundle (make wasm)
└── wasm/             # pack-wasm — the /files workspace app in Yew (`islands` feature), its DOM-free model, + shared yrs CRDT wrapper (server links it natively)

crates/cli/src/       # pack CLI (JSON-RPC client over /rpc)

skills/               # Pack's built-in skills, one `<name>/SKILL.md` each (compiled into pack-app)
```

## Documentation

- `docs/index.md` — docs map; `docs/_guidelines/` — what goes where (internal docs vs the `web/` site)
- `docs/patterns/conventions.md` — the rules changes must follow (models, handlers, procedures, tasks, CI gate)
- `docs/patterns/architecture.md` — runtime model: services, AppState, tasks, events
- `docs/ui/index.md` — web-app posture: the Yew workspace app at `/files` inside an askama/htmx shell, `make wasm`
- `docs/dx/` — local dev: getting started, secrets, dev ports, seeding, releases

## Key Patterns

- **`runtime::Service`** — implement `run(state, shutdown_rx)`, get `spawn()` for free.
- **Models** — live inside their subject module (`fs/`, `auth/`, `profiles/`), private fields with getters. `struct-patch` generates Patch types for partial updates. Soft-delete via `archived_at` — never hard-delete.
- **Procedures** — one typed `params -> result` op per struct in `http/procedures/`; wire shapes in `pack-api`; served over `/rpc` (all) and `/mcp` (catalogue). New agent/browser capability = new procedure, not a bespoke endpoint.
- **Handlers** — one file per handler, each exports `pub async fn handler(...)`. Organized under `views/` and `actions/`.
- **Tags** — junction-normalized (`fs_node_tag`), read through the `fs_node_with_tags` view (`tags` = own, `effective_tags` = own + inherited from ancestor folders). Namespaces are `name:` prefixes, derived not stored.
- **Events** — scoped (`User(Uuid)` or `Broadcast`), two-level serde tagging. SSE filters by scope.
- **Tasks** — timer-driven `runtime::Service`s under `tasks/`, no job queue. `index_drain` runs `fs/index.rs`: a write changes `fs_node.source_version`, which puts the document in the index backlog; write paths never enqueue.
- **pg-fs** — `FsNode` in `fs/node.rs` provides write/ls/mkdir/rm/mv/stat/resolve/set_tags, all scoped by `user_id`. A node is stored as `(parent_id, name)`; `path` is derived by trigger and never written by the app. Every folder is a real row, `rm` archives (`archived_at`), and readers go through `fs_node_with_tags`, which shows live rows only — a query on `fs_node` itself must filter `archived_at IS NULL`. `Document` (fs/document/) is the typestate for reads/locking: `Document::read/by_id/lock/unlock` — locked docs refuse writes, edits, CRDT updates, restore, and rm.
- **Branch DBs** — `bin/db.sh` derives the PostgreSQL database name from the git branch; one shared podman container on :43000 (pack owns the 43000 port band — docs/dx/dev-ports.md).

## Constraints

1. All CI checks must pass before merging (build, test, clippy, fmt).
5. Conventional commits (`feat:`, `fix:`, `docs:`, `chore:`, …) — PRs squash-merge, so the PR title is the commit; it drives the release version and changelog (`docs/dx/releases.md`).
2. Follow existing patterns — match style of existing code.
3. UUIDs throughout — no string IDs.
4. PostgreSQL for all storage — no SQLite.

## Do Not

- Push to main directly — create a PR
- Skip clippy warnings — fix them
- Add debug code (`println!`, `dbg!`) to commits
- Use `#[allow(dead_code)]` — remove unused code instead
- Create documentation files unless explicitly asked
