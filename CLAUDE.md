# Project Guide

Pack — Rust/Axum web server with PostgreSQL, pg-fs, HTMX, struct-patch models, and Apalis background tasks.

## Quick Reference

```bash
cargo build                    # Build
cargo test                     # Test
cargo clippy -- -D warnings    # Lint (warnings are errors)
cargo fmt -- --check           # Format check
make dev                       # Creates DB and starts server
make db-setup                  # Create branch DB, migrate, seed
make db-reset                  # Drop and recreate
make db-info                   # Show current DB info
cargo run --bin seed           # Seed the database
```

## Project Structure

```
crates/core/src/
├── lib.rs            # Core library exports
├── database/         # PostgreSQL pool + migrations
│   └── mod.rs        # Database connect, migrate
└── fs/               # pg-fs: PostgreSQL virtual filesystem
    ├── mod.rs         # Public exports
    ├── pgfs.rs        # PgFs struct (holds DB, exposes POSIX-like API)
    ├── ops.rs         # Filesystem operations (write, cat, ls, mkdir, rm, mv, stat, resolve, dump)
    ├── node.rs        # FsNode, FsStat, ResolveResult types
    ├── path.rs        # Path normalization + utilities
    └── error.rs       # FsError with typed error codes

crates/app/src/
├── main.rs           # Entry point: config, tracing, service spawning
├── config.rs         # Environment-based configuration (DATABASE_URL)
├── state.rs          # AppState: shared state (Database, PgFs, EventBus, TaskProducer)
├── runtime/          # Service trait + ShutdownHandle
├── http/             # HttpServer (Service impl)
│   ├── auth/         # OAuth (Google) + session extractors
│   │   └── google/   # login.rs, callback.rs
│   ├── html/         # HTMX page handlers
│   │   ├── files/    # views/ + actions/ — pg-fs file browser
│   │   ├── widgets/  # views/ + actions/ — widget CRUD
│   │   └── admin/    # views/ + actions/ — admin dashboard
│   ├── sse/          # Server-sent events
│   └── health/       # Liveness, readiness, version
├── database/         # Re-exports pack-core Database, app models
│   └── models/       # User, Widget (struct-patch for partial updates)
├── tasks/            # TaskProducer + TaskWorker (Service impl)
│   └── widget/       # ProcessWidgetTask
└── events/           # EventBus (broadcast channel for SSE)
```

## Documentation

- `docs/PATTERNS.md` — Coding conventions and architectural patterns
- `docs/SUCCESS_CRITERIA.md` — CI checks and quality gates
- `docs/CONTRIBUTING.md` — Contribution guide

## Key Patterns

- **`runtime::Service`** — implement `run(state, shutdown_rx)`, get `spawn()` for free.
- **Models** — private fields with getters. `struct-patch` generates Patch types for partial updates.
- **Handlers** — one file per handler, each exports `pub async fn handler(...)`. Organized under `views/` and `actions/`.
- **Events** — scoped (`User(Uuid)` or `Broadcast`), two-level serde tagging. SSE filters by scope.
- **Tasks** — `TaskProducer` (client in AppState) + `TaskWorker` (Service impl). Domain-scoped under `tasks/`.
- **pg-fs** — `PgFs` struct in `pack-core` wraps Database and provides write/cat/ls/mkdir/rm/mv/stat/resolve/dump.
- **Branch DBs** — `bin/db.sh` derives PostgreSQL database name from git branch for multi-worktree development.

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
