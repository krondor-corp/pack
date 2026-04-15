# Pack

A personal knowledge base that reads, writes, and retrieves itself for agents.

Pack stores Markdown documents in PostgreSQL, chunks and embeds them for retrieval, and exposes a chat UI plus an MCP tool surface so language models can read from — and write to — a user's notes with the same primitives used in the editor.

Each user gets their own pack: files, tags, chunks, and chat threads are all scoped to the owner. Signup is Google OAuth; new accounts are gated behind admin approval before they can access the app.

## Quick start

```bash
make db-setup           # create branch DB, run migrations, seed
make dev                # run the server at http://localhost:9000
```

See `docs/getting-started.md` for prerequisites (Rust, Postgres, pgvector) and first-run walkthrough.

## Stack

Rust / Axum / Tokio · PostgreSQL + pgvector (via sqlx) · Apalis for background jobs · Askama server-rendered templates · HTMX on the client · Milkdown editor (Yjs CRDT) · rig-core for LLM + embeddings.

## Layout

```
crates/
├── core/    # Domain: database, pg-fs, tags, embeddings, models. No HTTP.
├── crdt/    # CRDT state for the collaborative editor.
└── app/     # Axum server, HTMX handlers, Apalis worker, MCP endpoint.
```

## Commands

```bash
cargo build                      # build
cargo test                       # test (requires DB)
cargo clippy -- -D warnings      # lint
cargo fmt -- --check             # format
make db-setup                    # create branch DB + migrate + seed
make db-reset                    # drop & recreate
make deploy                      # Kamal production deploy
```

## Docs

- [Getting started](docs/getting-started.md)
- [Concepts](docs/concepts/) — pg-fs, chunking, tags/refs, chat+MCP, auth & ownership
- [Architecture](docs/architecture/) — runtime, services, events
- [Reference](docs/reference/) — HTTP routes, MCP tools, database models
- [Patterns](docs/PATTERNS.md) — code conventions
- [Deployment](docs/deployment/KAMAL.md) — production via Kamal
