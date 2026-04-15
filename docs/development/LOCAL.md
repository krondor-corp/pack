# Local development

Day-to-day commands, how branch databases work, and how to do without 1Password.

## Daily loop

```bash
make dev       # db-setup + cargo-watch + server on :9000
make test      # all tests, single-threaded (DB state shared)
make lint      # clippy -D warnings
make fmt       # cargo fmt --all
make fmt-check # fail if unformatted
```

`make dev` wraps `cargo watch -w crates -w crates/app/static -w crates/app/templates -x 'run --bin pack-app'`. Template and static file changes restart the server; client-side JS/CSS you'll need to reload the browser for.

## Branch databases

`bin/db.sh` derives the Postgres database name from your current git branch. Worktrees get isolated databases automatically.

```bash
make db-info     # show the current branch's DB name + connection URL
make db-setup    # create DB, run migrations, seed
make db-reset    # drop, recreate, migrate, seed
make db-seed     # seed only (idempotent)
make db-clean    # drop the current branch's DB
make db-nuke     # drop every Pack branch DB on this machine
```

Switching branches? `make db-setup` again — it's idempotent if the DB exists.

## Migrations

```bash
make db-migrate NAME=add_document_refs   # creates migrations/<ts>_add_document_refs.sql
```

Migrations live in the repo (tracked). `make db-setup` applies any new ones. There's no down-migration — forward-only, by convention.

## Without 1Password

`make dev` sources `bin/vault` which expects `op`. If you don't have 1Password:

```bash
export DATABASE_URL=$(./bin/db.sh endpoint)
export LISTEN_ADDRESS=127.0.0.1:9000
export HOST_NAME=http://localhost:9000
export SERVICE_SECRET=dev-secret-change-in-prod
export GOOGLE_CLIENT_ID=...       # or skip if you're bypassing OAuth
export GOOGLE_CLIENT_SECRET=...
export EMBEDDING_API_URL=...
export EMBEDDING_API_KEY=...
cargo watch -w crates -w crates/app/static -w crates/app/templates \
  -x 'run --bin pack-app'
```

For end-to-end tests that don't want to go through OAuth, forge a JWT against `SERVICE_SECRET` and set it as the `session` cookie. See `.claude/skills/e2e/SKILL.md` for the exact Python snippet.

## Seeding

`make db-seed` runs `cargo run --bin seed`. Idempotent — re-running won't duplicate. Creates:

- An admin user (`al@krondor.org`, stable UUID).
- A few sample documents under `/docs/`, `/notes/`.
- A handful of tags.

Edit `crates/seed/src/main.rs` to adjust.

## Running one test

```bash
DATABASE_URL=$(./bin/db.sh endpoint) cargo test --all -- --test-threads=1 test_name
```

`--test-threads=1` is important — tests share the branch DB.

## Inspecting the DB

```bash
make db-query SQL="SELECT path, tags FROM fs_node ORDER BY updated_at DESC LIMIT 10"
```

Or connect directly:

```bash
psql "$(./bin/db.sh endpoint)"
```

## Troubleshooting

- **`failed to bind :9000 — another process is holding the port`** → `lsof -ti :9000 | xargs kill`. `cargo watch` racing itself on restart is the usual cause.
- **Migration error on `make db-setup`** → `make db-reset` if you're happy losing the branch's data, otherwise inspect the migration file.
- **`cargo watch` not restarting on template changes** → make sure you're running via `make dev`, which includes `-w crates/app/templates`.
