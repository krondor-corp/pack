# Concepts

The small set of ideas the rest of Pack is built on. Read these once; everything else is implementation detail.

- [pg-fs](pg-fs.md) — Pack's filesystem lives in one Postgres table. Why, and what the API looks like.
- [Chunking and embeddings](chunking-and-embeddings.md) — how a document save becomes something the retriever can find.
- [Tags and refs](tags-and-refs.md) — the two organizational primitives: flat labels per document, directed links between documents.
- [Agents and MCP](chat-and-mcp.md) — one procedure registry, exposed over `/mcp` and `/rpc`, for external agents, the CLI, and the WASM islands. (The in-app chat was removed.)
- [Authentication and ownership](authentication-and-ownership.md) — OAuth, the admin approval gate, and how per-user pack isolation is enforced.
