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
| `created_at`, `updated_at` | timestamptz | |

Tags are **not** a column — they live in the `fs_node_tag` junction (below).
Reads that need tags go through the **`fs_node_with_tags` view**, which
derives two arrays per node: `tags` (own, active) and `effective_tags` (own ∪
ancestor-folder tags — folder tags are inherited). Write paths return
base-table rows whose tag fields deserialize empty (`#[sqlx(default)]`).

See [pg-fs](../concepts/pg-fs.md) and
[tags-and-refs](../concepts/tags-and-refs.md).

## `tag_definition`

The per-user tag registry — every tag is a real row here.

| Column | Type | Notes |
|---|---|---|
| `id` | uuid | |
| `user_id` | uuid | FK to `users.id`; ON DELETE CASCADE |
| `name` | text | unique per `(user_id, name)` when `archived_at IS NULL`; `namespace:value` names group into derived namespaces |
| `color` | text | hex |
| `description` | text | nullable |
| `archived_at` | timestamptz | soft-delete; archived tags vanish from views/hydration but junction rows survive for unarchive |
| `created_at`, `updated_at` | timestamptz | |

## `fs_node_tag`

Junction: node ↔ tag definition.

| Column | Type | Notes |
|---|---|---|
| `fs_node_id` | uuid | FK to `fs_node.id`; ON DELETE CASCADE |
| `tag_definition_id` | uuid | FK to `tag_definition.id`; ON DELETE CASCADE |

Primary key `(fs_node_id, tag_definition_id)`. Tag renames propagate
instantly — names are only stored once, in `tag_definition`.

## `profile` / `profile_tag`

Named tag bundles that attach to API keys (the write-stamp).

- `profile(id, user_id, name, description, archived_at, created_at, updated_at)`
  — name unique per user while active; soft-deleted via `archived_at`.
- `profile_tag(profile_id, tag_definition_id)` — junction, CASCADE both ways.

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
| `author_id` | uuid | nullable (e.g. agent writes) |
| `created_at` | timestamptz | |

Versions are written on flush boundaries (autosave bursts coalesce). Restoring
an old version appends a new forward version — history is never rewritten.

## `users`

| Column | Type | Notes |
|---|---|---|
| `id` | uuid | |
| `email` | text | unique |
| `name` | text | |
| `is_admin` | bool | |
| `approved_at` | timestamptz | null = pending approval; non-null = may access the app |
| `created_at`, `updated_at` | timestamptz | |

OAuth-provisioned on first login. Non-admin accounts start with `approved_at =
NULL` and are gated out of the app by `RequireUser` until an admin approves
them. Admins bypass the gate.

## `api_keys`

Bearer tokens for programmatic clients (MCP agents, the `pack` CLI, scripts).

| Column | Type | Notes |
|---|---|---|
| `id` | uuid | |
| `user_id` | uuid | FK to `users.id`; ON DELETE CASCADE |
| `name` | text | user-supplied label |
| `token_hash` | bytea | SHA-256 of the raw token; raw token shown once at mint |
| `prefix` | text | short display prefix (`pk_...`) |
| `profile_id` | uuid | nullable FK to `profile.id`; the key's writes are stamped with the profile's tags |
| `created_at`, `last_used_at`, `revoked_at` | timestamptz | `revoked_at IS NOT NULL` tombstones the key |

Managed from `/settings/api-keys` or minted via the device-code flow
(`/auth/device/*`). See
[authentication and ownership](../concepts/authentication-and-ownership.md).

## Chat tables (sunset)

`chat_thread` / `chat_message` / `chat_completion` persist the in-app chat.
The chat **UI was removed** and its workers are unregistered; the tables and
models remain for a future chat surface. See
[chat-and-mcp](../concepts/chat-and-mcp.md).
