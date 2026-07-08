# Procedures: the /rpc and /mcp tool surface

One registry of **procedures** (typed `params -> result` operations) serves
two JSON-RPC transports:

- **`POST /rpc`** — every procedure, raw result. Used by the WASM islands and
  the `pack` CLI. Method name = procedure name.
- **`POST /mcp`** — an opt-in catalogue of the same procedures wrapped in the
  MCP tool envelope (`content` + `structuredContent` + `isError`), for agents
  (Claude Desktop, Cursor, …) via `initialize` / `tools/list` / `tools/call`.

Sources: procedures in `crates/app/src/server/procedures/`, the MCP catalogue in
`crates/app/src/state.rs`, wire shapes in `crates/api/` (`pack-api` — shared
by the server, the CLI, and the browser islands).

## Catalogue

| Procedure | /mcp | What it does |
|---|---|---|
| `ping` | ✓ | Echo + authenticated user email. |
| `fs_ls` | ✓ | List a directory's children: path, kind, size, tags, updated_at. |
| `fs_cat` | ✓ | Read a document (content capped at 256 KiB) + metadata + tags. |
| `fs_stat` | ✓ | Metadata without content: kind, size, **tags + effective_tags**, `locked`, timestamps. Works for folders (incl. virtual). |
| `fs_find_by_tags` | ✓ | Nodes whose **effective** tags (own ∪ inherited from ancestor folders) overlap ANY of the given tags. |
| `fs_write` | ✓ | Create/overwrite a document; optional `tags` replaces its tag set; enqueues chunk+embed. `overwrite: true` required to clobber. |
| `fs_edit` | ✓ | Targeted unique-substring replacement; records a `document_version`; re-embeds. |
| `fs_rm` | ✓ | Delete a document/folder (chunks soft-archive). `recursive: true` for non-empty folders. Refused for locked documents. |
| `fs_lock` | ✓ | Freeze a document: writes, edits, restores, CRDT updates, and deletion are refused until unlocked. Idempotent. |
| `fs_unlock` | ✓ | Lift a lock. Idempotent. |
| `search_documents` | ✓ | Semantic search over chunks; optional `tags` filter (`match: all\|any`) against effective tags; `limit` 1–50. |
| `list_tags` | ✓ | The tag registry: name, color, description, timestamps. `include_archived`, `prefix` filters. |
| `get_tags` | ✓ | A node's `tags` (own) and `effective_tags` (own + inherited) by path. Works for folders and virtual paths. |
| `set_tags` | ✓ | **Replace** a document or folder's own tag set. Folder tags are inherited by all descendants. Call `get_tags` first to merge rather than clobber. |
| `create_tag` | — | Register a new tag (name may be namespaced `project:pack`; optional hex color). /rpc-only — used by the tag editor's create modal. |

## Tag semantics that matter to agents

- `set_tags` **replaces** — read with `get_tags`, merge, then write.
- Tagging a **folder** applies to everything inside it via `effective_tags`;
  documents keep their own tags on top.
- Tags must exist in the registry (`list_tags` / `create_tag`) — unknown names
  are rejected, there is no auto-create on write.
- If the caller authenticates with an **API key attached to a profile**, every
  write (`fs_write`, `fs_edit`, `set_tags`) is stamped with the profile's tags
  automatically. See [tags-and-refs](../concepts/tags-and-refs.md).

## Authentication

Session cookie (browser) or `Authorization: Bearer <api key>` (minted at
`/settings/api-keys`). Unauthenticated calls to `/rpc` or `/mcp` get a `401` +
`WWW-Authenticate: Bearer` — never a login redirect.

---

This table is hand-maintained. Source of truth: `procedures::registry()` and
the `McpServer::new` catalogue in `state.rs`. If this drifts, fix it.
