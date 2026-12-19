# Getting started

A first pass end-to-end: install prerequisites, create a branch database, start the server, write a document, search it.

## Prerequisites

- **Rust** — 1.79+ (edition 2021). `rustup` is fine.
- **podman** (or Docker) — Postgres runs in a local pgvector container on port 43000, managed by `bin/postgres`. `make db-setup` boots it for you.
- **confit** — resolves config + secrets from `confit.toml`; every `make` target and `bin/` script reads through it.
- **`cargo-watch`** — hot reload in dev. `cargo install cargo-watch`.
- **`wasm-pack`** — builds the WASM islands (`make wasm`). See [ui](../ui/index.md).
- **1Password CLI (`op`)** — confit's `openv://` source uses it to read the `pack-development` Environment for `make dev`. See [local.md](local.md) for the bypass.

## First run

From the repo root:

```bash
make db-setup    # boots Postgres (podman, :43000), creates a per-branch database, migrates, seeds
make wasm        # builds the WASM islands into crates/app/static/wasm/ (once, and after island changes)
make dev         # app + web with cargo-watch; ports printed on start (43050/43070 on main)
```

`make db-setup` derives the database name from your current git branch (via `bin/db.sh`), so multiple worktrees don't collide — branches share one Postgres container and isolate by database name. `make db-info` prints the name it picked. `make db-reset` nukes and recreates.

If you don't have 1Password set up, export the vars the `dev` target would otherwise resolve through confit:

```bash
export DATABASE_URL=$(./bin/db.sh endpoint)
# or just: make env   (materializes all of this to .env.dev via confit)
export LISTEN_ADDRESS=127.0.0.1:43050
export HOST_NAME=http://localhost:43050
export SERVICE_SECRET=dev-secret-change-in-prod
cargo watch -w crates -w crates/app/static -w crates/app/templates -x 'run --bin pack-app'
```

## Sign in

Locally, `make dev` turns on the dev login: open the app, keep the offered email (`al@krondor.org`, the seeded admin who owns the demo notes) or type any other, and you are in — see [local](./local.md#signing-in-locally). Production signs in with Google OAuth. For tests that should skip the login page entirely, forge a JWT against `SERVICE_SECRET` — see `.claude/skills/e2e/SKILL.md` for the exact payload.

## Write your first document

`http://localhost:43050/files` (on `main`; `make dev` prints your worktree's port) is the file browser. Click **New document**, enter a path like `notes/hello.md` (folders in the path are created automatically), type something in the editor, wait a second. The header shows "Saved".

What just happened:

1. The editor sent the change to the document's live room (`PUT /_sync/<id>`).
2. The room wrote the new content to the document's `FsNode` row, which changed its `source_version` and so put it in the index backlog.
3. The `index_drain` task picked it up ~30 seconds after the last edit, split the document into chunks, wrote them to `document_chunk`, and embedded them.

The **Chunks** tab on the document shows what the retriever will see. The **History** tab shows each flush boundary as a version.

## Search it

`Cmd/Ctrl + K` opens the palette, which runs the hybrid (keyword + semantic) chunk search. With one doc in the KB it's not much of a test — seed with a few more (via the editor) and try queries phrased differently from the text.

## Point an agent at it

There's no in-app chat — agents connect from outside. Mint an API key at `/settings/api-keys` and point an MCP client (Claude Desktop, Claude Code, Cursor) at `/mcp` with `Authorization: Bearer <key>`; it gets the same read/search/tag/write tools the web UI uses. See [agents and MCP](../product/agents-and-mcp.md).

## Next

- [pg-fs](../product/pg-fs.md) — why there's no filesystem.
- [Chunking and embeddings](../product/chunking-and-embeddings.md) — the save → chunk → embed → search loop in detail.
- [Agents and MCP](../product/agents-and-mcp.md) — how external MCP clients and the CLI use the same procedure surface.
