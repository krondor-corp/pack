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

## Install the CLI

```bash
curl -fsSL https://raw.githubusercontent.com/krondor-corp/pack/main/install.sh | sh
```

## Releases

Merging the standing release PR tags `pack-v<version>`, which builds the CLI
binaries and a versioned app image (`ghcr.io/krondor-corp/pack-app`). Commits
are [conventional](https://www.conventionalcommits.org/): they drive the
version bump and the changelog. See [docs/dx/releases.md](docs/dx/releases.md).

## Stack

Rust / Axum / Tokio · PostgreSQL + pgvector + pg_search (ParadeDB, via sqlx) · timer-driven
background services · Askama server-rendered templates · HTMX + Rust/WASM islands (Yew) on
the client · Milkdown editor (yrs CRDT) · Voyage embeddings.

## Docs

- [Docs index](docs/index.md) — the full map
- [Product](docs/product/index.md) — pg-fs, chunking, tags/refs, agents & MCP, auth & ownership
- [Patterns](docs/patterns/index.md) — architecture + conventions
- [DX](docs/dx/index.md) — getting started, local dev, secrets, ports, seeding
- [Releases](docs/dx/releases.md) — the release train, commit conventions
- Infrastructure, provisioning and deploys live in krondor's infrastructure repo, not here

End-user docs live on the public site: [pack.krondor.org/docs](https://pack.krondor.org/docs) (source in [`web/`](web)).
