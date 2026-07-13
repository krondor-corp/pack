# Pack

A personal knowledge base that reads, writes, and retrieves itself for agents.

Pack stores Markdown documents in PostgreSQL, chunks and embeds them for retrieval, and exposes an MCP tool surface (plus an RPC API and a CLI) so language models can read from — and write to — your notes with the same primitives you use in the editor.

## What Pack is

- **A document store.** Markdown files keyed by path, versioned, tagged, cross-linkable. Lives in Postgres (no filesystem) so every edit is a transaction.
- **A retrieval layer.** Documents are chunked on save, embedded, and indexed. The retriever is what MCP clients and the search UI query against.
- **An MCP server.** External agents (Claude Desktop, Cursor, other MCP clients) read, search, tag, and write documents via the same API the web UI uses. (The in-app chat was removed — agents come in through MCP now; see [agents and MCP](concepts/chat-and-mcp.md).)

## Who Pack is for

Individuals who want a first-class personal knowledge base they can also hand to an agent. Not a team wiki, not a CMS.

Each user gets their own pack — files, tags, chunks, and background jobs are scoped to the owner; nothing is shared across accounts. Signup is Google OAuth and new accounts are gated behind admin approval before they can access the app. See [authentication and ownership](concepts/authentication-and-ownership.md).

## Where to start

- [Getting started](getting-started.md) — install, seed, first document, first search.
- [Concepts](concepts/) — the small set of ideas that make the rest of the codebase make sense.
  - [pg-fs](concepts/pg-fs.md) — the virtual filesystem
  - [Chunking and embeddings](concepts/chunking-and-embeddings.md) — how saves become searches
  - [Tags and refs](concepts/tags-and-refs.md) — the two organizational primitives
  - [Agents and MCP](concepts/chat-and-mcp.md) — how agents read (and write) your KB
  - [Authentication and ownership](concepts/authentication-and-ownership.md) — OAuth, approval, per-user pack isolation
- [Architecture](architecture/) — the runtime, task, and event model.
- [Development](development/LOCAL.md) — day-to-day commands, branch DBs, migrations.
- [DX](dx/index.md) — secrets (1Password Environments) and the dev-port scheme.
- [Frontend](development/FRONTEND.md) — server-rendered askama + htmx with Rust/WASM islands.
- [Seeding](development/SEEDING.md) — how `fixtures/seed/` + the seed binary populate a branch DB.
- [Deployment](deployment/KAMAL.md) — production via Kamal.
- [Patterns](PATTERNS.md) — code conventions.
- [Reference](reference/) — MCP tool list, HTTP routes.

## Stack

Rust / Axum / Tokio · PostgreSQL (via sqlx) · Apalis for background jobs · Askama for templates · HTMX + Rust/WASM islands on the client · Milkdown in the editor · Voyage embeddings.
