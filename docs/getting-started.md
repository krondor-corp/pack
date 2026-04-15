# Getting started

A first pass end-to-end: install prerequisites, create a branch database, start the server, write a document, ask chat about it.

## Prerequisites

- **Rust** — 1.79+ (edition 2021). `rustup` is fine.
- **PostgreSQL** — 15+ running locally. Pack stores everything in Postgres, including files.
- **`cargo-watch`** — hot reload in dev. `cargo install cargo-watch`.
- **1Password CLI (`op`)** — only if you want to use the vault integration for local secrets. See [development/LOCAL.md](development/LOCAL.md) for the bypass.

## First run

From the repo root:

```bash
make db-setup    # creates a per-branch database, runs migrations, seeds
make dev         # starts the server at http://localhost:9000 with cargo-watch
```

`make db-setup` derives the database name from your current git branch (via `bin/db.sh`), so multiple worktrees don't collide. `make db-info` prints the name it picked. `make db-reset` nukes and recreates.

If you don't have 1Password set up, export the vars the `dev` target would otherwise pull from vault:

```bash
export DATABASE_URL=$(./bin/db.sh endpoint)
export LISTEN_ADDRESS=127.0.0.1:9000
export HOST_NAME=http://localhost:9000
export SERVICE_SECRET=dev-secret-change-in-prod
cargo watch -w crates -w crates/app/static -w crates/app/templates -x 'run --bin pack-app'
```

## Sign in

Pack uses Google OAuth. In dev, the seeded admin (`al@krondor.org`) maps to a stable UUID. If you want to bypass OAuth entirely for local testing, forge a JWT against `SERVICE_SECRET` — see `.claude/skills/e2e/SKILL.md` for the exact payload.

## Write your first document

`http://localhost:9000/files` is the file browser. Click **New file**, enter a path like `/notes/hello.md`, type something in the Milkdown editor, wait two seconds. The byline shows "Saved".

What just happened:

1. The editor autosaved to `PUT /files/save/notes/hello.md`.
2. The handler wrote a new `FsNode` row and enqueued a `ChunkAndEmbedTask`.
3. The task ran ~30 seconds after the last edit, split the document into chunks, embedded them, and wrote the results to `document_chunk`.

The **Chunks** tab on the document shows what the retriever will see. The **History** tab shows each flush boundary as a version.

## Search it

`/search` hits the chunk embeddings and returns the documents they belong to. With one doc in the KB it's not much of a test — seed with a few more (via the editor) and try semantic queries.

## Chat with it

`/chat` is a full-page chat. Ask a question your notes answer. The engine searches chunks, pulls relevant ones into context, streams a response, and shows the tool calls it made inline.

## Next

- [pg-fs](concepts/pg-fs.md) — why there's no filesystem.
- [Chunking and embeddings](concepts/chunking-and-embeddings.md) — the save → chunk → embed → search loop in detail.
- [Chat and MCP](concepts/chat-and-mcp.md) — how the chat uses the retriever, and how external MCP clients use the same surface.
