# Agents, MCP, and the sunset chat

Pack's knowledge base is agent-facing by design: one registry of typed
**procedures** is exposed over two JSON-RPC transports, and everything that
talks to Pack programmatically — MCP agents, the `pack` CLI, the browser's
WASM islands — speaks that same surface.

## The procedure registry

A procedure is a transport-neutral `params -> result` operation
(`crates/app/src/http/procedures/`). Transports wrap it:

- **`POST /rpc`** — every procedure, raw JSON-RPC result. Consumed by the WASM
  islands (session cookie) and the CLI (API key).
- **`POST /mcp`** — an opt-in catalogue of procedures wrapped as MCP tools
  (`initialize` / `tools/list` / `tools/call`, envelope with
  `content`/`structuredContent`/`isError`). Consumed by Claude Desktop,
  Cursor, and other agents.

See [mcp-tools.md](../reference/mcp-tools.md) for the full catalogue. Wire
shapes live in the `pack-api` crate, shared by server, CLI, and browser — one
contract, three clients.

## Agents as first-class writers

Agents don't just read. `fs_write` / `fs_edit` / `set_tags` let an agent
capture a conversation as a note, tag it, and cross-reference existing docs.
Two mechanisms keep agent writes well-behaved:

- **Tag write-stamp** — an API key attached to a profile stamps every write
  with the profile's tags, so an agent's memories are always labeled with
  their project. See [tags-and-refs](tags-and-refs.md).
- **Registry-only tags** — writes may only use registered tags; there's no
  auto-create, so an agent can't fragment the tag space with typos.

## Authentication

- **Browser / islands** — session cookie.
- **Agents / CLI** — `Authorization: Bearer <api key>`; keys are minted at
  `/settings/api-keys` or via the device-code flow (`pack login`).
- API surfaces (`/rpc`, `/mcp`) fail with `401` + `WWW-Authenticate`, never a
  login redirect.

## The chat (sunset)

Pack previously shipped an in-app chat (threads, streaming responses, inline
tool calls). The **UI has been removed** and its background workers
(`chat_completion`, `thread_title`) are unregistered — nothing can enqueue
them. The backend survives in the codebase for a future surface:

- engine + thread manager: `crates/app/src/chat/`
- models + tables: `chat_thread` / `chat_message` / `chat_completion`
- worker code: `crates/app/src/tasks/chat_completion/`, `tasks/thread_title/`

The design principle it proved still holds and now lives in the MCP/RPC
surface: the assistant had no private API — it called the same tools an
external agent would, which forced the tool surface to be good enough for
both. Re-enabling chat means re-adding routes/UI and uncommenting the worker
registrations in `tasks/mod.rs`.
