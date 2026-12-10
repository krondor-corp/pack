---
description: Run project checks (build, test, lint, format). Use when validating code quality, preparing for merge, or verifying changes pass CI.
allowed-tools:
  - Bash(make:*)
  - Bash(cargo:*)
  - Bash(./bin/db.sh info)
  - Bash(./bin/db.sh endpoint)
  - Bash(./bin/postgres status)
  - Read
  - Glob
  - Grep
---

Run the checks CI runs (`.github/workflows/ci.yml`) and report pass/fail for each.

## The gate

One Cargo workspace (`crates/api`, `crates/app`, `crates/cli`; `crates/app/wasm` is excluded from native builds).

| Check | Local command | CI runs |
|---|---|---|
| Format | `make fmt-check` | `cargo fmt --all -- --check` |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` | same |
| Build | `make build` | `cargo build --workspace` |
| Test | `make test` | `cargo test --workspace -- --test-threads=1` |

`make lint` omits `--all-targets`, so it does not lint test code. Use the full clippy command above to match CI.

## Steps

1. Run format, lint, and build. They need no services.
2. If the format check fails, run `make fmt` and re-run it.
3. Run `make test`. Tests need the branch database:
   - `./bin/postgres status` shows whether the shared podman Postgres (:43000) is up.
   - `make db-setup` creates and migrates the branch DB (idempotent).
   - Tests share one DB, so they run single-threaded. One test: `DATABASE_URL=$(./bin/db.sh endpoint) cargo test --all -- --test-threads=1 <name>`.
4. If anything under `crates/app/wasm/` changed, run `make wasm` (needs `wasm-pack`) to confirm the islands still build. CI does not cover this.
5. Report each check's status. For failures that can't be auto-fixed, quote the error and the file and line.

## Notes

- CI installs `stable` unpinned, so a new Rust release can introduce clippy lints that fail an unchanged tree. If clippy fails on code the branch didn't touch, say so rather than treating it as a regression from the change.
- Clippy warnings are errors. Fix them. Do not add `#[allow(...)]`.
