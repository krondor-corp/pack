# Conventions

The rules a change must follow. CI enforces the mechanical ones; review
enforces the rest.

## The gate

All of it must pass before merging (`ci.yml` runs the same set):

```bash
cargo build
cargo test                     # single-threaded against the branch DB: make test
cargo clippy -- -D warnings
cargo fmt -- --check
```

And the standards clippy can't see:

- No `println!`, `dbg!`, or `#[allow(dead_code)]` in committed code — remove
  unused code instead of allowing it.
- No `.unwrap()` on production paths — typed errors (`thiserror`) per module.
- UUIDs throughout — no string IDs.
- Soft-delete via `archived_at` — never hard-delete user data.
- PRs only — never push to main.

## Subject modules

Code lives with its subject (`fs/`, `profiles/`, `auth/`, `ai_ml/`): models,
their queries, and domain logic together. No `db.rs` / `common.rs` grab-bags —
a model's queries live in the model's file. Subjects must not import
`server/`; delivery depends on subjects, never the reverse.

## Models

Private fields, public getters. Partial updates go through `struct-patch` —
derive the Patch type and apply with `model.patch(patch, &db)`; don't write
bespoke `update_*` methods per field. Prefer proof-carrying types over raw
strings where validity matters (`Email`, `Tag`, `FsPath`) — parse and validate
at the boundary, then the type is the proof.

Typestates for lifecycle: `Document` wraps an `FsNode` (via `Deref`) and is
the only path for reads, versions, chunking, and locking — a locked document
refuses mutation end to end because the state is checked where the type is
constructed, not at each call site.

## Handlers

One file per handler; each exports a single `pub async fn handler(...)`.
Organized by domain under `server/http/html/<domain>/{views,actions}/`.
Askama template structs are declared in the same file as the handler that
renders them. Auth boundary wiring (extractors, OAuth, device flow) lives in
`server/http/auth/`.

## Procedures

Anything an agent, the CLI, or an island needs is a **procedure**, not a
bespoke endpoint: one file per op under `server/procedures/`, its wire shape
in `pack-api` where the input struct implements `Method` (`const NAME`,
`type Output`). The server side implements `Procedure: Method` with
`run(self, ctx)`; clients call by value (`call(&FsCat { path })`) and the
method name comes from the contract — never restate it. Register the op in
`procedures::registry()`; add it to the MCP catalogue in `state.rs` only if
agents should see it.

Names are consts in `pack-api` — anything that mentions a procedure by name
(descriptions, docs strings, the MCP catalogue) references the const, never a
string literal.

## Tasks

New background work = a domain directory under `tasks/` implementing the
`Task` trait (`WORKER_NAME`, `register(monitor, &TaskContext)`, `push`), one
line added to the worker's registration chain, enqueued via
`state.tasks`. Tasks that touch user data carry `user_id` in their payload —
an unanchored background job is a smell. Job ids are ULIDs; only
`TaskProducer` may insert (see [architecture](architecture.md)).

## Migrations

Forward-only, globally ordered, in `crates/app/migrations/`. Create with
`make db-migrate NAME=...`; there are no down-migrations. New user-data
tables follow the ownership recipe in
[authentication and ownership](../product/authentication-and-ownership.md#extending).

## Events

One file per event area under `events/`, registered in its `mod.rs`. Scoped
(`User(Uuid)` or `Broadcast`), two-level serde tagging. Subjects publish;
only `server/sse` delivers.
