# MCP tools

The tool surface Pack exposes over MCP. Source: `crates/app/src/http/mcp/tools/`.

## Read tools (shipped)

### `search_documents`

Semantic search over embedded chunks.

**Params:**
- `query: string` — natural-language query, embedded for retrieval.
- `tags?: string[]` — narrow to documents carrying all of these tags.
- `limit?: number` (default 10) — max chunks returned.

**Returns:** array of chunk records — content, source document path, heading path, score.

### `get_document`

Fetch one document's full content.

**Params:**
- `path: string` — absolute Pack path (`/notes/hello.md`).

**Returns:** `{ path, id, content, tags, created_at, updated_at }`.

### `list_documents`

Directory listing.

**Params:**
- `prefix?: string` — path prefix (`/notes/`, `/projects/alpha/`). Defaults to `/`.
- `tags?: string[]` — intersect with tag filter.

**Returns:** array of `{ path, id, tags, updated_at }`.

### `list_tags`

The distinct tag registry.

**Returns:** array of `{ tag, document_count }`.

## Write tools (in-flight — T-039)

### `fs_write`

Create or overwrite a document. Enqueues chunk+embed.

**Params:**
- `path: string`
- `content: string`
- `tags?: string[]`
- `overwrite?: bool` (default false) — guards against clobber when the path exists.

### `fs_rm`

Archive (default) or hard-delete.

**Params:**
- `path: string`
- `archive?: bool` (default true) — when false, hard-deletes.

### `set_tags`

Replace the tag set. Does not rewrite content.

**Params:**
- `path: string`
- `tags: string[]`

## Targeted-edit tool (in-flight — T-040)

### `fs_edit`

Claude-code-style string replacement. Requires `old_str` to be unique in the document.

**Params:**
- `path: string`
- `old_str: string`
- `new_str: string`

---

All tools accept MCP auth (session cookie or scoped API token). Single-tenant today; multi-user auth is a future task.
