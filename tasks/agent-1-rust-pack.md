# Agent 1: Rust Pack App Build

## Status: COMPLETE

All checks pass: `cargo check`, `cargo clippy -- -D warnings`, `cargo test`, `cargo fmt --check`.

## What was done

### 1. Workspace restructure
- **`crates/core/`** — new crate with `Database` (PgPool) and `PgFs` (pg-fs implementation)
- **`crates/app/`** — renamed from `generic-rust-app` to `pack-app`, depends on `pack-core`
- Workspace Cargo.toml: sqlx postgres (no sqlite), apalis + apalis-postgres

### 2. PostgreSQL migrations (`crates/core/migrations/`)
- `20260408000000_create_users.up.sql` — UUID PK, email unique, is_admin, timestamptz
- `20260408000001_create_widgets.up.sql` — UUID PK, status, archived_at, timestamptz  
- `20260408000002_create_fs_nodes.up.sql` — pg-fs schema with triggers (updated_at, path conflict check)

### 3. pg-fs core (`crates/core/src/fs/`)
- `PgFs` struct wrapping Database — mirrors TypeScript `@pg-fs/pg-fs` API
- Operations: `write`, `cat`, `ls`, `mkdir`, `rm`, `mv`, `stat`, `resolve`, `dump`
- Types: `FsNode`, `FsNodeType`, `FsStat`, `ResolveResult` (4-state: Document/Folder/Virtual/Nothing)
- Errors: `FsError` with typed codes (NOT_FOUND, ALREADY_EXISTS, NOT_A_DOCUMENT, etc.)
- Path utilities: normalize, parent, ancestors

### 4. App changes
- Config: `DATABASE_URL` env var (was `SQLITE_DATABASE_URL`)
- State: added `PgFs` to `AppState`
- Models: `User` and `Widget` updated for PG (Uuid native, DateTime<Utc>, $N params)
- Tasks: `apalis-postgres` `PostgresStorage` (was `apalis-sqlite`)
- Auth callback redirects to `/files` (was `/widgets`)

### 5. File browser UI (`http/html/files/`)
- Views: browser (root listing), show (document detail or folder listing), new, edit
- Actions: create, update, delete, mkdir
- Templates: browser.html, folder.html, detail.html, form.html

### 6. Branding
- "pack" throughout (was "generic")
- Deep indigo/blue theme in style.css
- Updated all templates: base, app, wrapper, home, index, login
- Nav sidebar: Files + Widgets + Admin
- Admin dashboard: added Files count stat

### 7. Infrastructure
- `bin/db.sh`: PostgreSQL with branch-based database names, `endpoint` command
- Makefile: `DATABASE_URL=$(./bin/db.sh endpoint)`, `pack-app` binary name
- Dockerfile: multi-stage for `pack-app`, includes `crates/core`
- CLAUDE.md: updated for new structure

## Files touched (DO NOT TOUCH without coordinating)
- `rust/Cargo.toml`
- `rust/crates/core/**`
- `rust/crates/app/Cargo.toml`
- `rust/crates/app/src/**`
- `rust/crates/app/bin/seed.rs`
- `rust/crates/app/templates/**`
- `rust/crates/app/static/style.css`
- `rust/bin/db.sh`
- `rust/Makefile`
- `rust/Dockerfile`
- `rust/CLAUDE.md`
