# Project Layout

Overview of the codebase structure.

## Directory Structure

```
.
├── crates/                      # Rust workspace (subject-organized single app crate)
│   ├── api/                     # pack-api: shared wire shapes (server ⇄ CLI ⇄ WASM)
│   ├── app/                     # pack-app: the whole application
│   │   ├── src/
│   │   │   ├── fs/              # THE knowledge-base subject: node, path, tags/, chunks/,
│   │   │   │                    #   versions, search/, refs/, sync/ — each owns its queries
│   │   │   ├── profiles/        # Tag bundles attached to API keys (write-stamp)
│   │   │   ├── auth/            # User + ApiKey models (HTTP wiring in server/auth)
│   │   │   ├── db/              # Postgres pool + migrate
│   │   │   ├── server/          # Delivery: http/ (auth, html, mcp, rpc, health), sse/ (route), procedures/
│   │   │   ├── events/          # EventBus + event types (subjects publish; server/sse delivers)
│   │   │   ├── tasks/           # Apalis background jobs (chunk_embed, cleanup, keepalive)
│   │   │   ├── runtime/         # Service trait + shutdown
│   │   │   └── main.rs          # Entry point
│   │   ├── migrations/          # SQL migrations (forward-only, globally ordered)
│   │   ├── bin/seed.rs          # Seed binary
│   │   ├── templates/           # Askama: layouts/, pages/, partials/ (tree_pane.html, tag_row.html, …)
│   │   ├── static/              # JS/CSS + wasm/ (built bundle, via `make wasm`)
│   │   └── wasm/                # pack-wasm: Yew islands (`islands` feature) + shared yrs CRDT
│   │                            #   wrapper the server links natively
│   └── cli/                     # pack CLI (device-code login, fs/search commands)
│
├── bin/                         # Scripts (all read config through confit)
│   ├── bootstrap                # First-time server setup + Postgres accessory
│   ├── config                   # Sourceable: derives BRANCH/BRANCH_SLUG/DB_NAME
│   ├── db.sh                    # Branch-database lifecycle (setup/reset/seed/…)
│   ├── deploy                   # Deploy helper
│   ├── iac                      # Terraform wrapper
│   ├── kamal                    # Kamal wrapper (SSH key via `confit ssh`)
│   ├── postgres                 # Local Postgres container (podman, port 43000)
│   ├── ssh                      # SSH into the production server
│   └── tfc                      # Terraform Cloud management
│
├── config/
│   └── deploy/                  # Kamal service configs (ERB calling `confit resolve`)
│       ├── app.yml              # The app + Postgres accessory
│       └── docs.yml             # Docs (Jekyll) site
│
├── iac/                         # Infrastructure as Code
│   ├── modules/                 # Reusable Terraform modules
│   └── stages/                  # production/, container-registry/
│
├── docs/                        # Documentation
├── web /                        # Jekyll site site
├── fixtures/                    # Test fixtures
│
├── confit.toml                  # Project config + secret references (op://, tf://)
├── Dockerfile                   # Production container (multi-stage Rust build)
├── Makefile                     # Root-level commands
└── CLAUDE.md                    # Project guide
```

## Key Files

- `crates/app/src/main.rs` — server entry point (`pack-app` binary)
- `crates/app/bin/seed.rs` — idempotent sample-data seeder (`cargo run --bin seed`)
- `crates/cli/src/main.rs` — the `pack` CLI entry point
- `crates/app/wasm/src/lib.rs` — WASM island mount points (built by `make wasm`)
- `confit.toml` — single source of truth for project config, vaults, and credentials
- `Makefile` — root build orchestration

## Entry Points

| Binary | Entry Point | Notes |
|---------|-------------|-------|
| `pack-app` | `crates/app/src/main.rs` | The only production binary; serves HTTP on `LISTEN_ADDRESS` (dev: 4305x per worktree, prod: 3000) |
| `seed` | `crates/app/bin/seed.rs` | Dev tool, idempotent |
| `pack` (CLI) | `crates/cli/src/main.rs` | Talks to the server over `/rpc` with an API key |

`crates/app/wasm` (`pack-wasm`) is a workspace member but excluded from `default-members` — it only builds for wasm32 via `make wasm`, which outputs `pack_wasm.js` + `pack_wasm_bg.wasm` into `crates/app/static/wasm/`. See [development/FRONTEND.md](development/FRONTEND.md).

## Configuration

- `confit.toml` — project name, DNS, vaults, credentials (`op://` 1Password and `tf://` terraform references, `secret://` masking, `{ref}` interpolation)
- `bin/config` — sourceable shell helpers; derives branch slug + database name
- `config/deploy/*.yml` — Kamal deployment configs
- `iac/stages/*` — Terraform environment configs

## Tests

- `crates/*/src/**` — unit tests, co-located
- `crates/app/tests/` — integration tests (share the branch DB; run single-threaded)

## Build Output

- `target/` — Cargo build artifacts (not committed)
- `crates/app/static/wasm/` — WASM island bundle (committed; regenerate with `make wasm`)
