# pg-fs — the Postgres virtual filesystem

Pack has no filesystem. Every document and folder lives in one table, `fs_node`, in Postgres.

## Why

A "personal KB" has two jobs: store text reliably, and expose it to tools that need transactional reads and writes against it. A real filesystem is bad at this. It has no transactions. It has no relational queries against metadata. Tags, backlinks, versions, and search all become bolt-on indices with their own consistency problems.

Putting the filesystem inside Postgres collapses that: writes, tag changes, version snapshots, and chunk updates are one transaction. Search and backlinks are SQL. Multiple processes (web, chat engine, MCP server, background workers) share one source of truth.

## The shape

A single table:

```sql
fs_node (
  id         uuid primary key,
  user_id    uuid not null references users(id) on delete cascade,
  path       text not null,       -- "/notes/hello.md"
  type       text,                -- 'document' | 'folder'
  content    text,                -- null for folders
  tags       text[],               -- normalized lowercase slugs
  created_at timestamptz,
  updated_at timestamptz,
  unique (user_id, path)
)
```

Every row belongs to exactly one user. `path` is unique *per user*, not globally — two users can have a `/notes/hello.md` and they're independent documents. Hierarchy-invariant triggers (no document-under-document, no document-where-children-exist) are scoped to `user_id`. See [authentication and ownership](authentication-and-ownership.md) for how this is enforced end-to-end.

Folders are rows with `type = 'folder'` and `content = null`. They exist so the tree UI has stable IDs to drag onto, but writes don't require pre-creating parents — `FsNode::write` creates missing ancestors automatically.

## The API

`PgFs` (`crates/core/src/fs/`) wraps `Database` and exposes POSIX-like operations:

| Method | What it does |
|---|---|
| `write(path, content)` | Create or overwrite. Creates missing parent folders. Returns the new `FsNode`. |
| `cat(path)` / `cat_by_id(id)` | Read one document. |
| `ls(path, opts)` | List children of a folder. |
| `mkdir(path)` | Create a folder explicitly. Errors if the path exists. |
| `rm(path, opts)` | Archive (default) or hard-delete. |
| `mv(from, to)` | Rename or relocate. Updates descendant paths inside one transaction. |
| `stat(path)` | Metadata without content. |
| `resolve(path)` | Walks a path and tells you what's there (document, folder, missing). |

Each method returns a typed `FsError`: `NotFound`, `AlreadyExists`, `NotADocument`, `NotAFolder`, `NotEmpty`, `InvalidPath`, plus a pass-through for tag validation and sqlx errors.

## Why `fs_node` has a `tags` column

Tags could live in a join table. They don't, because:

- Every document read needs its tags — a join per read is hot-path overhead.
- Postgres array ops (`@>`, `&&`, GIN index) are fast and query-natural.
- Writes are atomic with the document.

Tag metadata (name, color, description) lives in a separate `tag_definition` table that's also scoped per user. See [tags and refs](tags-and-refs.md).

See [tags-and-refs.md](tags-and-refs.md) for how the tag API layers on top.

## What's not in pg-fs

- **Chunks and versions.** Those are separate tables (`document_chunk`, `document_version`) keyed by `fs_node.id`. They're derived state, updated by background tasks or flush boundaries.
- **Embeddings.** Also separate — see [chunking-and-embeddings.md](chunking-and-embeddings.md).
- **Refs (backlinks).** Parsed out of document content on render; currently via an `ILIKE` scan, migrating to a persistent edge table. See [tags-and-refs.md](tags-and-refs.md).
