# MCP tools scope — filesystem + semantic search

Owner: `mcp` worker. Depends on: Phase 2 tool registry (T-003).

Two tool groups to land once T-003 (the `Tool` trait + `ToolRegistry`) is in:

1. **Filesystem tools** — let an MCP client traverse and read pg-fs.
2. **Search tool** — semantic search over `document_chunk` via chunker's pipeline.

Both reuse the existing `RequireUser` auth — a tool call runs as the authenticated caller. No per-user data scoping exists at the pg-fs layer today, so these tools are *workspace-wide* from the caller's perspective; this matches the existing HTML handler behavior and is fine until we add multi-tenancy.

---

## Group A — Filesystem tools

All tools call `pack_core::database::models::FsNode::*` directly (no wrapper struct). Serialization is plain JSON in MCP `content` blocks; keep payloads lean — these go into LLM context.

### `fs_ls`

List the direct children of a directory path.

```json
{
  "name": "fs_ls",
  "description": "List the immediate children of a directory in the document filesystem. Returns each entry's path, kind (file|dir), and size in bytes (for files).",
  "inputSchema": {
    "type": "object",
    "properties": {
      "path": { "type": "string", "description": "Absolute pg-fs path, e.g. '/' or '/notes'." },
      "include_archived": { "type": "boolean", "default": false }
    },
    "required": ["path"],
    "additionalProperties": false
  }
}
```

**Impl sketch** — `FsNode::ls(&db, &FsPath::parse(&path)?, &LsOptions { include_archived })`. Map each node to `{ path, kind, size_bytes, updated_at }`. JSON-encode, emit as a single text content block (or structured content if the client supports it).

**Errors** — invalid path → `-32602`; not a directory / not found → tool result with `isError: true` and a human message.

### `fs_cat`

Read a file's full contents.

```json
{
  "name": "fs_cat",
  "description": "Read a document by its pg-fs path. Returns the file's text content and metadata.",
  "inputSchema": {
    "type": "object",
    "properties": {
      "path": { "type": "string" }
    },
    "required": ["path"],
    "additionalProperties": false
  }
}
```

**Impl** — `FsNode::cat(&db, &path)`. Emit content + metadata (path, kind, size, tags, updated_at). For very large files, cap at ~256KB and indicate truncation in metadata.

### `fs_stat`

Metadata only, no content. Cheap.

```json
{
  "name": "fs_stat",
  "description": "Return metadata for a path without reading content: kind, size, tags, timestamps.",
  "inputSchema": {
    "type": "object",
    "properties": { "path": { "type": "string" } },
    "required": ["path"],
    "additionalProperties": false
  }
}
```

**Impl** — `FsNode::stat(&db, &path)`.

### `fs_find_by_tags`

Filter documents by a tag set. Uses the existing `FsNode::find_by_tags` method.

```json
{
  "name": "fs_find_by_tags",
  "description": "List documents tagged with ALL of the given tags. Tags must be canonical (e.g. 'email', 'user:<uuid>').",
  "inputSchema": {
    "type": "object",
    "properties": {
      "tags": {
        "type": "array",
        "items": { "type": "string" },
        "minItems": 1
      }
    },
    "required": ["tags"],
    "additionalProperties": false
  }
}
```

**Impl** — `FsNode::find_by_tags(&db, &tags.iter().map(String::as_str).collect::<Vec<_>>())`. Emit a compact list `{ path, tags, updated_at }`.

### (helper, not strictly needed) `list_tags`

Exists so the LLM can discover valid tag names before calling `fs_find_by_tags` or a tag-filtered search. Thin wrapper over `TagDefinition::list`. Defer unless an LLM demonstrably needs it; `fs_find_by_tags` can return `-32602` with "unknown tag: X (known: Y, Z)" as a cheaper alternative.

---

## Group B — Semantic search

Single tool, backed by `search_documents` from `crates/app/src/ai/search.rs`.

### `search_documents`

```json
{
  "name": "search_documents",
  "description": "Semantic search over document chunks using cosine similarity against a Voyage contextual embedding of the query. Returns the top K chunks with path, heading trail, content excerpt, and similarity score.",
  "inputSchema": {
    "type": "object",
    "properties": {
      "query": { "type": "string", "description": "Natural-language search query." },
      "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 20 }
    },
    "required": ["query"],
    "additionalProperties": false
  }
}
```

**Impl** — `crate::ai::search::search_documents(&state.database, &state.ai, query, limit).await`. The function already caps `limit` to 50 and returns `Ok(vec![])` for empty queries; nothing to add.

**Output shape per hit** — `{ fs_node_id, path, heading_path, content, score }`. `content` is one chunk's text (≤ ~800 tokens per chunker's cap), so even 20 hits fit comfortably.

**Errors** — `EmbedError` → `-32603` (internal error) with a sanitized message (don't leak API-key-related details); `sqlx::Error` → `-32603`.

**Out of scope** (tracked in chunker's roadmap, not mine):
- BM25 / hybrid retrieval
- Tag-filter pre-pass
- Per-user / per-workspace ACLs
- Pagination beyond `limit`

---

## Cross-cutting concerns

### Dependency on T-003 (tool registry)

Neither group should land before the tool registry. If we add `fs_ls` alongside `ping` in the hardcoded `match`, the handler bloats fast and each subsequent tool touches the same file. Registry first; tools against the registry second.

### State slice

The registry's `Tool::call` signature needs to accept a state reference. Pragmatic path: `fn call(&self, user: &User, args: &Value, state: &AppState)` — passes the whole `AppState`. Tighten later (e.g. `ToolCtx { db, ai }`) once a second consumer forces the abstraction.

### Testing pattern

Extend `crates/app/tests/mcp_integration.rs` with per-tool cases:

- Seed one fs_node (`FsNode::write(&db, &FsPath::parse("/itest/hello.md")?, Some("# Hello\nworld"))`) in test setup.
- `fs_ls "/"` — assert the `itest` dir appears.
- `fs_cat "/itest/hello.md"` — assert content matches.
- `search_documents query="hello"` — may return the seeded doc if chunker's post-write task has run; assert the shape rather than the content to keep the test deterministic (or explicitly invoke the chunk-and-embed task synchronously in test setup).

### Task breakdown

- **T-006 — FS traversal tools** (fs_ls, fs_cat, fs_stat, fs_find_by_tags). One PR, four `Tool` impls + registry wiring + integration tests.
- **T-007 — Semantic search tool** (search_documents). Separate PR so chunker's in-flight search surface can stabilize independently.

Order: T-003 → T-006 / T-007 (can land in parallel once T-003 is green).

### Gaps to flag upstream

- **Chunker**: `search_documents` is solid for Phase 1. No request.
- **Tagger**: no immediate blocker, but if we want tag-filtered search in Phase 2, I'll need tagger to extend `search_documents` with an optional `tags: &[&str]` filter. File that as a tagger task when Phase 2 lands.
- **fs_node**: no changes needed for these tools. If we later want search results grouped by user/workspace, we'll need per-user scoping at the model layer — cross-cutting change, file as an orch-owned task.
