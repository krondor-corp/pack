# Agents and MCP

Pack's knowledge base is agent-facing by design: one registry of typed
**procedures** is exposed over two JSON-RPC transports, and everything that
talks to Pack programmatically — MCP agents, the `pack` CLI, the browser's
WASM islands — speaks that same surface.

## The procedure registry

A procedure is a transport-neutral `params -> result` operation
(`crates/app/src/server/procedures/`). Transports wrap it:

- **`POST /rpc`** — every procedure, raw JSON-RPC result. Consumed by the WASM
  islands (session cookie) and the CLI (API key).
- **`POST /mcp`** — an opt-in catalogue of procedures wrapped as MCP tools
  (`initialize` / `tools/list` / `tools/call`, envelope with
  `content`/`structuredContent`/`isError`). Consumed by Claude Desktop,
  Cursor, and other agents.

Wire shapes live in the `pack-api` crate, shared by server, CLI, and
browser — one contract, three clients. The input struct *is* the method:
each implements `Method` (`const NAME`, `type Output`), so a procedure's
name exists in exactly one place.

## The catalogue

Source of truth: `procedures::registry()` (everything) and the `McpServer`
allowlist in `state.rs` (what agents see). Today every procedure is on MCP
except `create_tag`, which is `/rpc`-only — it exists for the tag editor's
create modal; agents use registered tags.

| Procedure | What it does |
|---|---|
| `whoami` | The authenticated user (email, admin) — the auth smoke test. |
| `fs_ls` | List a directory's children: path, kind, size, tags, updated_at. |
| `fs_cat` | Read a document (content capped) + metadata + tags. |
| `fs_stat` | Metadata without content: kind, size, tags + effective_tags, `locked`, timestamps. Works for folders (incl. virtual). |
| `fs_find_by_tags` | Nodes whose **effective** tags (own ∪ inherited) overlap ANY of the given tags. |
| `fs_write` | Create/overwrite a document; optional `tags` replaces its tag set; enqueues chunk+embed. `overwrite: true` required to clobber. |
| `fs_edit` | Targeted unique-substring replacement; records a version; re-embeds. |
| `fs_rm` | Delete a document/folder (chunks soft-archive). `recursive: true` for non-empty folders. Refused for locked documents. |
| `fs_lock` / `fs_unlock` | Freeze/unfreeze a document — locked docs refuse writes, edits, restores, CRDT updates, and deletion. Idempotent. |
| `search_documents` | Hybrid search (BM25 + vector, RRF-fused) over chunks; optional `tags` filter (`match: all\|any`) against effective tags. |
| `list_tags` | The tag registry: name, color, description. `include_archived`, `prefix` filters. |
| `get_tags` | A node's `tags` (own) and `effective_tags` by path. |
| `set_tags` | **Replace** a node's own tag set — read with `get_tags` first to merge rather than clobber. |
| `create_tag` (rpc-only) | Register a new tag (namespaced names allowed; optional hex color). |

Tag semantics that matter to agents: `set_tags` replaces; folder tags are
inherited by everything inside via `effective_tags`; tags must already exist
in the registry — unknown names are rejected, there is no auto-create on
write.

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

## The chat (removed)

Pack previously shipped an in-app chat (threads, streaming responses, inline
tool calls). It has been **removed entirely** — UI, engine, workers, models,
and tables (the code lives in git history if a chat surface ever returns).

The design principle it proved still holds and now lives in the MCP/RPC
surface: the assistant had no private API — it called the same tools an
external agent would, which forced the tool surface to be good enough for
both.
