# Database models

The core tables. Source: `crates/core/src/database/models/` and `migrations/`.

## `fs_node`

The virtual filesystem. One row per document or folder.

| Column | Type | Notes |
|---|---|---|
| `id` | uuid | primary key |
| `user_id` | uuid | FK to `users.id`; ON DELETE CASCADE |
| `path` | text | includes leading `/`; unique per `(user_id, path)` |
| `type` | text | `document` or `folder` |
| `content` | text | null for folders |
| `tags` | text[] | normalized lowercase slugs; GIN-indexed |
| `created_at`, `updated_at` | timestamptz | |

See [pg-fs](../concepts/pg-fs.md) and [authentication and ownership](../concepts/authentication-and-ownership.md).

## `document_chunk`

Derived state: the output of the chunk+embed pipeline.

| Column | Type | Notes |
|---|---|---|
| `id` | uuid | |
| `fs_node_id` | uuid | FK to `fs_node.id`; ON DELETE SET NULL |
| `source_fs_node_id` | uuid | stable reference even after delete |
| `position` | int | ordering within the document |
| `heading_path` | text[] | e.g. `["Architecture", "Runtime"]` |
| `content` | text | the chunk |
| `embedding` | vector | pgvector column |
| `archived_at` | timestamptz | null = live; set when superseded |
| `created_at` | timestamptz | |

See [chunking-and-embeddings](../concepts/chunking-and-embeddings.md).

## `document_version`

Per-flush snapshots. Append-only.

| Column | Type | Notes |
|---|---|---|
| `id` | uuid | |
| `fs_node_id` | uuid | |
| `seq` | bigint | monotonic per document |
| `content_text` | text | full snapshot |
| `author_id` | uuid | nullable (e.g. MCP writes without a user session) |
| `created_at` | timestamptz | |

Versions are written on flush boundaries (autosave bursts coalesce). Restoring an old version appends a new forward version — history is never rewritten.

## `tag`

Not a row per tag — there's no tag table. The distinct set is derived from `fs_node.tags`. The `tag` module in `pack-core` contains validation and normalization.

## `chat_thread` / `chat_message` / `chat_tool_call`

The chat persistence layer.

- `chat_thread(id, title, user_id, created_at, updated_at)`
- `chat_message(id, thread_id, role, content, created_at)`
- `chat_tool_call(id, message_id, name, input, output, created_at)`

Threads show up in `/chat`. Tool calls render inline under the assistant turn that made them.

## `users`

| Column | Type | Notes |
|---|---|---|
| `id` | uuid | |
| `email` | text | unique |
| `name` | text | |
| `is_admin` | bool | |
| `approved_at` | timestamptz | null = pending approval; non-null = may access the app |
| `created_at`, `updated_at` | timestamptz | |

OAuth-provisioned on first login. Non-admin accounts start with `approved_at = NULL` and are gated out of the app by `RequireUser` until an admin approves them. Admins bypass the gate.

## `tag_definition`

Per-user tag ontology — name, color, description metadata for the tags that appear in `fs_node.tags[]`.

| Column | Type | Notes |
|---|---|---|
| `id` | uuid | |
| `user_id` | uuid | FK to `users.id`; ON DELETE CASCADE |
| `name` | text | unique per `(user_id, name)` when `archived_at IS NULL` |
| `color` | text | |
| `description` | text | nullable |
| `archived_at` | timestamptz | soft-delete; hard deletes are not permitted |
| `created_at`, `updated_at` | timestamptz | |

## `api_keys`

Bearer tokens for MCP clients that can't carry session cookies (Claude Desktop, Cursor, etc.).

| Column | Type | Notes |
|---|---|---|
| `id` | uuid | |
| `user_id` | uuid | FK to `users.id`; ON DELETE CASCADE |
| `name` | text | user-supplied label |
| `token_hash` | bytea | SHA-256 of the raw token; raw token shown once at mint |
| `prefix` | text | short display prefix (`pk_...`) |
| `created_at`, `last_used_at`, `revoked_at` | timestamptz | `revoked_at IS NOT NULL` tombstones the key |

Managed from `/settings/api-keys`. See [authentication and ownership](../concepts/authentication-and-ownership.md).
