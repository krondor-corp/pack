# Concepts

The small set of ideas the rest of Pack is built on. Read these once; everything else is implementation detail.

- [pg-fs](pg-fs.md) — Pack's filesystem lives in one Postgres table. Why, and what the API looks like.
- [Chunking and embeddings](chunking-and-embeddings.md) — how a document save becomes something the retriever can find.
- [Tags and refs](tags-and-refs.md) — the two organizational primitives: flat labels per document, directed links between documents.
- [Chat and MCP](chat-and-mcp.md) — the in-app chat is an MCP client over the same tool surface external agents use.
- [Authentication and ownership](authentication-and-ownership.md) — OAuth, the admin approval gate, and how per-user pack isolation is enforced.
