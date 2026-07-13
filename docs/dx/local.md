# Local development

Day-to-day commands, how branch databases work, and how to do without 1Password.

## Daily loop

```bash
make dev       # db-setup + .env.dev + app (:4305x) + site (:4307x) — ports per worktree
make test      # all tests, single-threaded (DB state shared)
make lint      # clippy -D warnings
make fmt       # cargo fmt --all
make fmt-check # fail if unformatted
make wasm      # rebuild the WASM islands (tag UI) — needs wasm-pack
```

`make dev` wraps `cargo watch -w crates -w crates/app/static -w crates/app/templates -x 'run --bin pack-app'`. Template and static file changes restart the server; client-side JS/CSS you'll need to reload the browser for.

Run `make wasm` once before your first `make dev` (and again after changing anything under `crates/app/wasm/`) — the tag picker and other islands are Rust compiled to WASM, served from `crates/app/static/wasm/`. See [ui](../ui/index.md).

## Secrets — confit + 1Password Environments (see [secrets.md](./secrets.md))

All config lives in `confit.toml` at the repo root. `make dev` materializes the dev env profile once:

```bash
confit export env.dev --reveal --format dotenv -o .env.dev   # also: make env
```

then cargo-watch runs with that file sourced. The `[env.dev]` profile holds everything the app needs — the secrets (`openv://` reads against the `pack-development` 1Password Environment: `VOYAGE_API_KEY`, `GOOGLE_O_AUTH_CLIENT_ID/SECRET`) and the non-secret vars (`DATABASE_URL`, `LISTEN_ADDRESS`, `HOST_NAME`, `DOCS_URL`, `SERVICE_SECRET`) in one place. `confit validate` (or `make validate`) checks that everything resolves.

## Branch databases

Postgres runs in one shared podman container (`pack-postgres`, pgvector image, port 43000) managed by `bin/postgres` (`up` / `down` / `endpoint` / `connect` / `status`). The image, port, and runtime come from `confit.toml` (`[accessories.postgres]`, `[runtime]`).

`bin/db.sh` derives the Postgres database name from your current git branch. Worktrees get isolated databases automatically — isolation is by database *name*, not by port; every branch shares the one container.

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

`make dev` resolves the `[env.dev]` secrets through confit's `openv://` source, which needs the 1Password CLI (`op`). If you don't have 1Password, skip confit and export the vars yourself:

```bash
export DATABASE_URL=$(./bin/db.sh endpoint)
export LISTEN_ADDRESS=127.0.0.1:43050
export HOST_NAME=http://localhost:43050
export SERVICE_SECRET=dev-secret-change-in-prod
export GOOGLE_O_AUTH_CLIENT_ID=...       # or skip if you're bypassing OAuth
export GOOGLE_O_AUTH_CLIENT_SECRET=...
export VOYAGE_API_KEY=...
cargo watch -w crates -w crates/app/static -w crates/app/templates \
  -x 'run --bin pack-app'
```

For end-to-end tests that don't want to go through OAuth, forge a JWT against `SERVICE_SECRET` and set it as the `session` cookie. See `.claude/skills/e2e/SKILL.md` for the exact Python snippet.

## Seeding

`make db-seed` runs `cargo run --bin seed`. Idempotent — re-running won't duplicate. Creates:

- An admin user (`al@krondor.org`, stable UUID).
- A few sample documents under `/docs/`, `/notes/`.
- A handful of tags.

Edit `crates/app/bin/seed.rs` to adjust — the corpus markdown lives in `fixtures/seed/`; see [seeding.md](seeding.md) for how the two fit together.

## Running one test

```bash
DATABASE_URL=$(./bin/db.sh endpoint) cargo test --all -- --test-threads=1 test_name
```

`--test-threads=1` is important — tests share the branch DB.

## Inspecting the DB

```bash
make db-query SQL="SELECT path, updated_at FROM fs_node ORDER BY updated_at DESC LIMIT 10"
```

Or connect directly:

```bash
psql "$(./bin/db.sh endpoint)"
```

## Troubleshooting

- **`failed to bind — another process is holding the port`** → `lsof -ti :$(bash -c 'source bin/config && echo $APP_PORT') | xargs kill`. `cargo watch` racing itself on restart is the usual cause.
- **Postgres connection refused** → `./bin/postgres status`, then `./bin/postgres up` (podman container on :43000).
- **Tag picker renders as an empty box** → stale or missing WASM bundle; run `make wasm`.
- **Migration error on `make db-setup`** → `make db-reset` if you're happy losing the branch's data, otherwise inspect the migration file.
- **`cargo watch` not restarting on template changes** → make sure you're running via `make dev`, which includes `-w crates/app/templates`.
