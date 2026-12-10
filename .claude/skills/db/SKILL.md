---
description: Manage the branch database and SQL migrations. Use when changing the schema, adding a migration, or setting up or inspecting the local Postgres.
allowed-tools:
  - Bash(make db-info)
  - Bash(make db-setup)
  - Bash(make db-seed)
  - Bash(make db-migrate:*)
  - Bash(./bin/db.sh info)
  - Bash(./bin/db.sh endpoint)
  - Bash(./bin/postgres status)
  - Bash(git diff:*)
  - Bash(git status:*)
  - Read
  - Write
  - Edit
  - Glob
  - Grep
---

Schema changes are plain SQL migrations in `crates/app/migrations/`, applied by sqlx. Full reference: `docs/dx/local.md`.

## Layout

- One shared podman container (`pack-postgres`, pgvector image, port 43000), managed by `bin/postgres`.
- `bin/db.sh` derives the database name from the git branch: `pack` on main, `pack_<branch_slug>` elsewhere. Worktrees are isolated by database name, not port.

## Commands

| Command | What it does |
|---|---|
| `make db-info` | Branch, DB name, URL, tables |
| `make db-setup` | Start Postgres if needed, create the DB, migrate, seed. Idempotent |
| `make db-seed` | Seed only. Idempotent |
| `make db-migrate NAME=add_foo` | Create `migrations/<timestamp>_add_foo.up.sql` |
| `make db-query SQL="..."` | Run SQL against the branch DB |
| `make db-reset` | Drop, recreate, migrate, seed. Destroys the branch's data |
| `make db-clean` | Drop the branch DB |
| `make db-nuke` | Drop every Pack database on this machine |

Ask before running `db-reset`, `db-clean`, or `db-nuke`, and before any `db-query` that writes.

## Adding a migration

1. `make db-migrate NAME=<snake_case_description>`.
2. Write the SQL. Follow the existing files in `crates/app/migrations/`.
3. `make db-setup` to apply it.
4. Update the model in its subject module (`fs/`, `auth/`, `profiles/`). Queries live beside the model.
5. `make test`.

## Rules

- Forward-only. There are no down migrations. Never edit a migration that has been pushed; write a new one.
- UUID primary keys. No string IDs.
- Tables holding user data get `user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE`, with natural-key uniqueness scoped to `(user_id, ...)`. See `docs/product/authentication-and-ownership.md`.
- Soft-delete with `archived_at`. Do not hard-delete.
- Tags are read through the `fs_node_with_tags` view. A migration that changes `fs_node` or `fs_node_tag` must keep that view correct.

## Troubleshooting

- Connection refused: `./bin/postgres status`, then `./bin/postgres up`.
- Migration error on `make db-setup`: read the failing file. `make db-reset` only if losing the branch's data is acceptable.
