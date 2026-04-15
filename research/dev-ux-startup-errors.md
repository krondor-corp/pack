# Dev UX — startup errors hang instead of fail-fast

## Observed failure mode

```
INFO  pack_app::http: listening on 127.0.0.1:9000
ERROR pack_app::http: failed to bind 127.0.0.1:9000: Address already in use
INFO  Worker chunk_embed stopped
INFO  Worker chat_completion stopped
ERROR pack_app::tasks: task monitor error: Worker `chunk_embed`: Failed to consume task stream: WORKER_ALREADY_EXISTS
ERROR pack_app::runtime: failed to shut down within 30s
[exit 4]
```

User reports this happens "a bunch" during dev.

## Root causes (three, same shape)

### 1. `HttpServer::run` returns on bind-fail without signalling shutdown
`crates/app/src/http/mod.rs:44-50` — `bind` fails → log + return. Other services keep running. `ShutdownHandle::wait` blocks on `graceful_waiter` (waiting for SIGINT/SIGTERM) forever. User must ctrl-C.

### 2. `TaskWorker::run` returns on monitor-error without signalling shutdown
`crates/app/src/tasks/mod.rs:128-133` — `monitor.run()` errors (`WORKER_ALREADY_EXISTS` from stale Apalis rows) → log + return. Same hang pattern.

### 3. Stale Apalis worker rows survive crashed instances
The apalis worker table (`worker_id TEXT`, see migration `20260408000003_create_apalis_schema.up.sql:113`) retains registration rows from the previous process. If that process didn't shut down cleanly (panic, kill, hung), the next boot's worker registration hits a unique-violation on the worker name.

Combined effect: a port collision or a previous-crashed-run leaves the next `cargo run` immediately broken — and it hangs on startup instead of failing cleanly, so the dev has to ctrl-C and wait 30s.

## Fix direction

### A. Fatal-startup-error propagation
Give `Service::run` a way to signal "I cannot continue — shut the whole process down." Options:

1. **Return `Result<(), RunError>`** from `Service::run` + have `ShutdownHandle` abort on first error. Clean but invasive — every service changes signature.
2. **Give services a `shutdown_tx` (sender) alongside `shutdown_rx`.** On fatal error, the service `tx.send(())` itself, which fires everyone else's `rx.changed()`. No signature change, small runtime tweak. **Preferred.**
3. **Just `std::process::exit(4)` from the service.** Blunt but effective. Loses graceful shutdown of peers.

Preferred = option 2. Wire into `Service::spawn` or pass both halves of the watch channel into `run`.

### B. Stale Apalis worker cleanup on boot
Before calling `monitor.run()`, sweep stale rows. Two flavours:

1. **Delete on boot.** `DELETE FROM apalis_workers WHERE name IN ('chunk_embed', 'chat_completion')` — simple, but racy if two pack-app instances boot in parallel (dev, probably fine).
2. **Unique worker_id per boot.** `worker_id = uuid::Uuid::new_v4()` — avoids deletions, apalis schema already has the column. Old rows age out or get cleaned by a sweep.

Preferred = option 2 if Apalis supports it at the call-site (check `apalis::prelude::Worker` constructors); else option 1.

### C. Friendlier port-in-use message
On `EADDRINUSE`, emit a hint: `"Address already in use — try: lsof -ti :9000 | xargs kill"`. Tiny; 3-line tweak.

### D. Stretch: `make dev` kills previous instance
`bin/dev.sh` or `Makefile` target could `lsof -ti :$PORT | xargs kill -9 2>/dev/null` before starting. Out of scope of this task — file separately if wanted.

## Acceptance

- [ ] HTTP bind failure: process exits with a clear message within <2s, no 30s hang.
- [ ] Apalis monitor error (or any worker error): process exits within <2s.
- [ ] Re-running `cargo run` after a hung previous instance does not fail with WORKER_ALREADY_EXISTS.
- [ ] Port-in-use error message includes the "kill the pid" hint.
- [ ] No change to graceful shutdown on SIGINT/SIGTERM (peers still drain cleanly).
- [ ] `cargo build && cargo clippy -p pack-app -- -D warnings && cargo test` clean.

## Files expected

- `crates/app/src/runtime/mod.rs` — watch channel extension (tx alongside rx).
- `crates/app/src/http/mod.rs` — fatal-error signal on bind failure, friendly message.
- `crates/app/src/tasks/mod.rs` — fatal-error signal on monitor failure, stale-worker cleanup.
- `crates/app/src/main.rs` — plumb the new channel.
- possibly `crates/core/migrations/*` if schema-level cleanup chosen over runtime-level.

## Out of scope

- Apalis-upstream changes.
- Replacing Apalis.
- `make dev` killing previous instances (file as follow-up if wanted).
