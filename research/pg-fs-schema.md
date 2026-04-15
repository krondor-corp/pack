---
name: pg-fs schema and API
description: PostgreSQL-based virtual filesystem - single table design with POSIX-like operations
type: reference
---

## pg-fs: PostgreSQL Virtual Filesystem

**Source**: https://github.com/krondor-corp/pg-fs (TypeScript/Kysely)

### Schema - Single Table

```sql
CREATE TABLE fs_node (
  id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
  path       TEXT NOT NULL UNIQUE,
  type       TEXT NOT NULL CHECK (type IN ('document', 'folder')),
  content    TEXT,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  CHECK (
    (type = 'folder' AND content IS NULL) OR
    (type = 'document')
  )
);
```

**Index**: btree with `text_pattern_ops` on `path` for prefix queries.

**Triggers**:
1. `fs_node_updated_at` - auto-set updated_at on UPDATE
2. `fs_node_path_conflict_check` - enforces hierarchy invariants

### 4-State Path Resolution

| State | Meaning |
|-------|---------|
| `document` | Row exists with type='document' |
| `folder` | Row exists with type='folder' (sentinel) |
| `virtual` | No row but child rows exist (implicit folder) |
| `nothing` | No row, no children |

### Operations

- `write(path, content)` - upsert document, auto-create parent folders
- `cat(path)` - read document content
- `ls(path, {deep?})` - list children (shallow or recursive)
- `mkdir(path)` - create folder sentinel
- `rm(path, {recursive?})` - delete node(s)
- `mv(src, dst)` - atomic move/rename (rewrites descendant paths)
- `stat(path)` - metadata (type, size, timestamps)
- `resolve(path)` - 4-state resolution
- `dump()` - export all nodes

### Error Codes

`NOT_FOUND`, `ALREADY_EXISTS`, `NOT_A_DOCUMENT`, `NOT_A_FOLDER`, `NOT_EMPTY`, `INVALID_PATH`, `PARENT_NOT_FOUND`

### Key Design Notes

- Folders can be explicit (sentinel rows) or implicit (virtual - inferred from children)
- Parent auto-creation on write using savepoints
- Path normalization: must start with `/`, resolve `.` and `..`
- Atomic subtree moves via SQL `substr()` path rewriting
- All writes in transactions with savepoint protection
