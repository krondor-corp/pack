# Product

Pack is a personal knowledge base that reads, writes, and retrieves itself for
agents: Markdown documents stored in PostgreSQL, chunked and embedded for
retrieval, exposed over an MCP tool surface (plus an RPC API and a CLI) so
language models can read from — and write to — your notes with the same
primitives you use in the editor.

## What pack is

- **A document store.** Markdown files keyed by path, versioned, tagged,
  cross-linkable. Lives in Postgres (no filesystem) so every edit is a
  transaction.
- **A retrieval layer.** Documents are chunked on save, embedded, and indexed.
  The retriever is what MCP clients and the search UI query against.
- **An MCP server.** External agents (Claude Desktop, Claude Code, Cursor)
  read, search, tag, and write documents via the same procedures the web UI
  uses.

## Who pack is for

Individuals who want a first-class personal knowledge base they can also hand
to an agent. Not a team wiki, not a CMS. Each user gets their own pack —
files, tags, chunks, and background jobs are scoped to the owner; nothing is
shared across accounts.

## The ideas

The small set of concepts the rest of the codebase is built on. Read these
once; everything else is implementation detail.

- [pg-fs](pg-fs.md) — pack's filesystem lives in one Postgres table. Why, and
  what the API looks like.
- [Chunking and embeddings](chunking-and-embeddings.md) — how a document save
  becomes something the retriever can find.
- [Tags and refs](tags-and-refs.md) — the two organizational primitives: flat
  labels per node, directed links between documents.
- [Agents and MCP](agents-and-mcp.md) — one procedure registry, exposed over
  `/mcp` and `/rpc`, for external agents, the CLI, and the WASM islands.
- [Authentication and ownership](authentication-and-ownership.md) — OAuth, the
  admin approval gate, and how per-user pack isolation is enforced.
