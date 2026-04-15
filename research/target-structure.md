---
name: target repo structure
description: End-state repo structure - rust/ contents pulled up to root, py/ and ts/ removed
type: project
---

## Target Repository Structure

The final repo should be a single Rust project at the root level. The multi-language template structure goes away.

### What changes

- Everything under `rust/` gets pulled up to the repo root (e.g. `rust/crates/` → `crates/`, `rust/Cargo.toml` → `Cargo.toml`)
- `py/` is removed entirely
- `ts/` is removed entirely
- Root `Makefile`, `Dockerfile`, etc. become Rust-only

### Timing

This is a final migration step — finish building the Rust app first, then restructure. Don't move files while agents are actively editing under `rust/`.
