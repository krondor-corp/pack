# Authentication and ownership

Pack is multi-user but not collaborative: every account sees only its own files, tags, chunks, chat threads, and background jobs. This page describes how that boundary is enforced from the edge of the HTTP server down to the database.

## Identity

- **Google OAuth.** `/auth/google/login` → Google → `/auth/google/callback`. On first login Pack provisions a row in `users` keyed by email. No password, no local signup.
- **Session.** A signed JWT (HS256, `SERVICE_SECRET`) in the `session` cookie. Decoded on every request by the `RequireUser` extractor.
- **Bearer tokens.** For MCP clients that can't send cookies. `/settings/api-keys` mints a token (shown once); clients send `Authorization: Bearer <token>`. Verified by SHA-256 lookup into `api_keys`, gated by `revoked_at IS NULL`.

Both paths converge on the same `User` value. Everything downstream sees the same `user.id()` regardless of how the caller authenticated.

## Approval gate

New Google signups are not auto-admitted. `users.approved_at` starts `NULL`; `RequireUser` rejects callers whose `approved_at IS NULL` unless they are admins:

- Browser flow → redirect to `/pending-approval`, a public page with `mailto:al@krondor.org`.
- MCP (Bearer) flow → `401` with a JSON body flagging the account as pending.

Admins approve pending users from `/admin`. Admins are auto-approved so the seeded bootstrap admin never locks themselves out.

## Authorization — per-user packs

The fundamental invariant: **a user can only see and mutate data they own.**

### Schema
- `fs_node` has `user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE`, with `UNIQUE (user_id, path)` — two users can each have `/notes/hello.md` independently.
- `tag_definition` has `user_id` with `UNIQUE (user_id, name) WHERE archived_at IS NULL`.
- `document_chunk`, `document_version`, `chat_thread`, `api_keys` are all keyed back to a user (directly via `user_id` or transitively via `fs_node.user_id`).

### Runtime
- Every `PgFs` / `FsNode` method that reads or mutates takes `user_id` and scopes its query. There is no unfiltered accessor.
- HTTP handlers extract `RequireUser(user)` and thread `user.id()` into model calls.
- The CRDT sync room for a document rejects connections from users who don't own the underlying `fs_node` — stored as `ActiveDoc.owner_id` and checked at load/apply/get-state.
- MCP tools (`fs_ls`, `fs_write`, `search`, `list_tags`, …) receive the calling `user: &User` and forward `user.id()` to the same scoped models the HTTP handlers use.
- `/settings/jobs` filters the apalis job queue: tasks that carry `user_id` in their payload are matched on that column; `ChunkAndEmbedTask` joins `fs_node` and filters `fs.user_id = $1`; unanchored tasks (keepalive) don't appear.

### Cross-user lookups
Attempts to read another user's node by id or path return `NotFound` (404), not `Forbidden` (403). Hiding existence is cheaper than explaining it and avoids leaking enumeration signals. The `cross_user_paths_are_isolated` integration test is the load-bearing guard for this behavior.

## What's explicitly not supported

- **Sharing.** No cross-user grants, no public links, no read-only views.
- **Admin read-across.** Admins can approve and promote other users, and see system-wide user/file counts, but they cannot read or edit another user's documents from within the app.
- **Team tags.** Tag ontologies are per user. Two users can each have a `work` tag; they are unrelated.

If any of that changes, it becomes a design question about a sharing primitive, not a flag on an existing model.

## Extending

When you add a new table that stores user data, you almost certainly want:

1. `user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE`
2. Any natural-key uniqueness scoped to `(user_id, …)` instead of global
3. Every model method that reads or mutates takes `user_id` as its first scoping argument
4. A test that inserts rows for two users with overlapping keys and asserts each user's queries see only their own

Handlers get the `user_id` for free from `RequireUser`. MCP tools get it from the `user: &User` argument. Background tasks should carry `user_id` in their payload and use it when fanning out — an unanchored background job is a smell.
