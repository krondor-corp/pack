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

`make dev` wraps `cargo watch -w crates -w crates/app/static -w crates/app/templates -x 'run -p pack-app --features dev-login --bin pack-app'`. Template and static file changes restart the server; client-side JS/CSS you'll need to reload the browser for.

Run `make wasm` once before your first `make dev` (and again after changing anything under `crates/app/wasm/`) — the tag picker and other islands are Rust compiled to WASM, served from `crates/app/static/wasm/`. See [ui](../ui/index.md).

## Signing in locally

The app's login providers are a list in `PACK_AUTH` (unset means `google`).
`make dev` builds with `--features dev-login` and sets the list to
`dev-trust`: open the app, type any email, and you are signed in as an
approved admin. No Google account or OAuth client is needed. The form starts
with `al@krondor.org`, the seeded admin who owns the demo notes; any other
email is a new, empty account.

Dev-trust trusts whoever is at the keyboard, so it is fenced in twice: the
code exists only in `dev-login` builds (release and Docker builds don't have
it and refuse to start if `PACK_AUTH` lists it), and the app refuses it
unless `HOST_NAME` is loopback or a `.local` name.

To exercise real Google OAuth too, list both in `[env.dev]` of
`confit.toml` (`PACK_AUTH = "dev-trust,google"`, plus the two
`GOOGLE_O_AUTH_*` values); `/login` then offers both. Every provider starts
the session through the same code (`server/http/auth/session.rs`); only who
asserts the email differs.

## The local MCP server in Claude Code

`make dev` also runs `make mcp-dev` (`bin/mcp-dev`), which registers this
checkout's app with Claude Code as the MCP server **`pack-dev`**:
`http://localhost:4305x/mcp`, authenticated with the dev API key the seed
gives the admin ([seeding](./seeding.md#the-dev-api-key)). A Claude Code
session started in this directory then has the local tools and skills
(slash commands `/mcp__pack-dev__<name>`) beside the production `pack`
server.

The entry is local-scoped: it lives in Claude Code's own config, keyed to
this directory, so nothing is written to the repo and each worktree points
at its own port. A session that was already open picks it up on restart, or
with `/mcp` → reconnect once the app is up. Remove it with
`claude mcp remove pack-dev -s local`.

## Secrets — confit + 1Password Environments (see [secrets.md](./secrets.md))

All config lives in `confit.toml` at the repo root. `make dev` materializes the dev env profile once:

```bash
confit export env.dev --reveal --format dotenv -o .env.dev   # also: make env
```

then cargo-watch runs with that file sourced. The `[env.dev]` profile holds everything the app needs — the one secret (an `openv://` read against the `pack-development` 1Password Environment: `VOYAGE_API_KEY`) and the non-secret vars (`DATABASE_URL`, `LISTEN_ADDRESS`, `HOST_NAME`, `DOCS_URL`, `SERVICE_SECRET`, `PACK_AUTH`) in one place. `confit validate` (or `make validate`) checks that everything resolves.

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

`make dev` resolves the `[env.dev]` secret through confit's `openv://` source, which needs the 1Password CLI (`op`). If you don't have 1Password, skip confit and export the vars yourself:

```bash
export DATABASE_URL=$(./bin/db.sh endpoint)
export LISTEN_ADDRESS=127.0.0.1:43050
export HOST_NAME=http://localhost:43050
export SERVICE_SECRET=dev-secret-change-in-prod
export PACK_AUTH=dev-trust               # sign in by typing an email
export VOYAGE_API_KEY=...                # any value boots; search needs a real one
cargo watch -w crates -w crates/app/static -w crates/app/templates \
  -x 'run -p pack-app --features dev-login --bin pack-app'
```

For end-to-end tests that don't want to go through a login page, forge a JWT against `SERVICE_SECRET` and set it as the `session` cookie. See `.claude/skills/e2e/SKILL.md` for the exact Python snippet.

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
