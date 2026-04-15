# Chat and MCP

Pack exposes its knowledge base through two surfaces: an in-app chat, and an MCP server. Both share the same retriever and the same tool definitions — the chat uses them internally; MCP exposes them to external clients (Claude Desktop, Cursor, other agents).

## Chat

`/chat` is a full-page list of threads. A thread is a message history plus the tool calls its assistant turns made. Streaming responses, tool-call visibility inline, and history persists across restarts.

### The engine

- **Provider** — Anthropic via the official SDK, with a streaming event loop. OpenAI-compatible providers are pluggable at the adapter layer.
- **Tools** — the same ones the MCP server exposes (see below). The engine registers them on start; the model decides which to call.
- **Context** — retriever results from `search_documents` are injected as a system note on the turn that called the tool. No auto-context; no "pack everything you've ever written into the prompt" — that would be expensive and imprecise.
- **State** — threads are rows; messages are rows; tool calls are rows. Nothing in memory that isn't also in Postgres.

### The stream

Responses stream token-by-token via SSE (`/_events` channel, scoped per user). The chat UI reads the stream and appends. Tool calls appear as expandable blocks inline with the assistant text — you see what the model did to get its answer.

## MCP server

Same codebase, different binding. `/mcp` speaks the [Model Context Protocol](https://modelcontextprotocol.io) JSON-RPC shape. External clients register Pack as a tool source and get read/write access to the KB without ever touching HTML.

### Current tools

| Tool | What it does |
|---|---|
| `search_documents` | Semantic search with optional tag filter. Returns chunks + their source paths. |
| `get_document` | Read a document by path or id. |
| `list_documents` | Flat list of documents, filterable by path prefix and tags. |
| `list_tags` | The distinct tag set. |

### Coming (T-039 / T-040)

| Tool | What it does |
|---|---|
| `fs_write` | Create or overwrite a document; optional `tags`. Same code path as editor save — enqueues chunk+embed. |
| `fs_rm` | Archive (default) or hard-delete. |
| `set_tags` | Replace the tag set on a document without rewriting content. |
| `fs_edit` | Targeted string replacement inside a document (no full rewrite). |

Once these ship, an agent can author documents from a chat transcript — capture a conversation as a note, tag it, cross-reference existing docs — without ever opening the web UI.

## Why the same tools on both surfaces

Because the chat *is* an MCP client. The engine doesn't have a private API into pg-fs; it calls the same JSON-RPC surface an external agent would. That forces the tool surface to be good enough for humans-via-agents and good enough for agents-directly, and surfaces latency or ergonomic gaps early.

## Authentication

- **Chat** — session cookie, same as the rest of the UI.
- **MCP** — same cookie, or a scoped API token. Single-tenant, admin-only today; multi-user auth is a future task.
