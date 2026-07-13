# Pack

A personal knowledge base that reads, writes, and retrieves itself for agents.

Pack stores Markdown documents in PostgreSQL, chunks and embeds them for
retrieval, and exposes an MCP tool surface (plus an RPC API and a CLI) so
language models can read from — and write to — a user's notes with the same
primitives used in the editor.

Each user gets their own pack: files, tags, chunks, and background jobs are
all scoped to the owner. Signup is Google OAuth; new accounts are gated behind
admin approval before they can access the app.

## Quick start

```bash
make db-setup           # create branch DB, run migrations, seed
make wasm               # build the browser islands (once, needs wasm-pack)
make dev                # app + site; ports printed on start
```

See [docs/dx/getting-started.md](docs/dx/getting-started.md) for
prerequisites and the first-run walkthrough.

## Stack

Rust / Axum / Tokio · PostgreSQL + pgvector (via sqlx) · Apalis for background
jobs · Askama server-rendered templates · HTMX + Rust/WASM islands (Yew) on
the client · Milkdown editor (yrs CRDT) · Voyage embeddings.

## Docs

- [Docs index](docs/index.md) — the full map
- [Product](docs/product/index.md) — pg-fs, chunking, tags/refs, agents & MCP, auth & ownership
- [Patterns](docs/patterns/index.md) — architecture + conventions
- [DX](docs/dx/index.md) — getting started, local dev, secrets, ports, seeding
- [DevOps](docs/devops/index.md) — infrastructure, provisioning, deploys

End-user docs live on the public site: [pack.krondor.org/docs](https://pack.krondor.org/docs) (source in [`web/`](web)).
