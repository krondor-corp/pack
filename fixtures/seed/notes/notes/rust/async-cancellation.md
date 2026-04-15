# Async cancellation in tokio — what actually happens

related: {{REF:/notes/rust/service-traits.md}}, {{REF:/notes/postgres/mvcc-notes.md}}

Every time I explain tokio cancellation to someone I end up drawing the same picture on a whiteboard, so I'm writing it down. The mental model most people start with — "cancelling a task kills it" — is wrong in a way that matters. Cancellation in tokio is just *dropping the future*. That's it. There is no signal, no poison pill, no thread interrupt. The runtime stops polling, the future's destructor runs, and whatever state it was holding gets unwound.

This is elegant and also a trap.

## Drop semantics at the await point

A future is a state machine. Each `.await` is a suspension point. When the runtime drops the future mid-execution, it's dropping whatever variant of that state machine it was in — which means any locals that were live across the current `.await` get their destructors called, in reverse order, right now, on the current thread.

That sounds fine until you realize what "locals" can include:

```rust
async fn charge_customer(db: &PgPool, customer: Uuid, cents: i64) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query!("UPDATE balances SET cents = cents - $1 WHERE id = $2", cents, customer)
        .execute(&mut *tx).await?;
    external_http_call().await?; // <-- cancel here
    tx.commit().await?;
    Ok(())
}
```

If the caller's future is dropped while we're parked inside `external_http_call().await`, the `Transaction` local gets dropped. sqlx's `Drop` impl for `Transaction` schedules a rollback on the connection, but it does it by spawning onto the runtime — so you *probably* don't leak the row lock, but you absolutely can if the runtime is shutting down. I have logs of this on a Friday evening deploy where we got stuck holding a row-level lock for long enough that an unrelated request's `SELECT ... FOR UPDATE` timed out.

The rule I've settled on: **never hold a `sqlx::Transaction` across an `.await` that isn't another sqlx call on the same transaction.** If you need to call an external API mid-transaction, buffer the work, commit, then do the call, then do a compensating update. MVCC makes this less painful than it sounds — see {{REF:/notes/postgres/mvcc-notes.md}}.

## select! as the canonical cancel point

The reason `tokio::select!` is load-bearing is that it's the one place in idiomatic tokio code where cancellation is explicit and scoped. You write:

```rust
tokio::select! {
    biased;
    _ = shutdown_rx.changed() => {
        tracing::info!("shutdown signalled, draining");
        drain().await;
    }
    result = do_work() => {
        handle(result);
    }
}
```

The `biased` matters. Without it, select polls branches in random order, and under heavy load you'll occasionally process one more request after a shutdown signal because the work branch got polled first. With `biased`, shutdown always wins the tie.

When the `shutdown_rx.changed()` branch fires, `do_work()` is dropped — not cancelled-via-signal, *dropped*. Everything I said above about Drop running at the current suspension point applies.

## JoinHandle::abort is a softer weapon than it looks

`handle.abort()` sets a flag on the task such that the next poll returns `Poll::Ready(Err(JoinError::cancelled))` without executing any more of the future, and then drops the future. Key word: *next poll*. If the task is currently parked on a syscall (say, inside a blocking DNS lookup via the threadpool), `abort()` does not interrupt the syscall. It waits.

For anything CPU-bound or I/O-bound in a way you control, `abort()` plus a reasonable timeout is fine. For spawn_blocking work, abort is effectively advisory — the blocking thread runs to completion, and the result gets thrown away.

This is why I prefer cooperative shutdown (a watch channel + select) over abort for anything important. Abort is for "this task is clearly hung, I'm cutting it loose, I'll accept the leak."

## Structured concurrency, approximately

Rust doesn't have real structured concurrency yet, but `tokio_util::task::TaskTracker` gets you most of the way for the server-shutdown case:

```rust
let tracker = TaskTracker::new();
for req in incoming {
    tracker.spawn(handle_request(req, state.clone()));
}
tracker.close();
tracker.wait().await; // blocks until every spawned task finishes
```

Pair that with a `CancellationToken` passed into each `handle_request`, and you have: shutdown flips the token, every in-flight handler observes it at its next select point, finishes or bails cleanly, and the tracker's `wait()` returns. That's the shape of graceful shutdown in every `Service` impl in this repo (see {{REF:/notes/rust/service-traits.md}} for how we wire it).

The part people miss: `TaskTracker::spawn` returns a `JoinHandle`, but you almost never want to hold onto it. If you do, and you `.await` it inside another task that itself might be cancelled, you've now got a nested cancellation problem — dropping the outer future drops the join handle, which detaches the task, which runs to completion *without* anyone waiting for it. The tracker is the answer. Let it own lifetimes.

## The one-future-per-task rule

I've started treating this as a hard rule: **each tokio task should own exactly one top-level future, and that future should have exactly one cancellation point (a select with shutdown).** Every nested `.await` inside that future is just linear await-as-usual — no inner selects that could swallow a cancellation, no spawned futures that outlive the parent.

When I've violated this rule, it's always been because I was trying to "parallelize" something inside a handler with `tokio::spawn`. The spawned task escapes the request's cancellation scope — if the client disconnects, the parent future is dropped, but the spawned child keeps running, hitting the database, burning a connection from the pool, maybe even writing a row that the client will never learn about.

The fix is almost always `FuturesUnordered` or `try_join!` instead of `spawn`. Same concurrency, cancellation still propagates cleanly because everything is under one task.

## What I reach for in review

When I'm reviewing someone's async code, I scan for:

1. `tokio::spawn` inside a request handler — almost always wrong.
2. A `sqlx::Transaction` (or any lock guard) held across an `.await` that isn't obviously on the same resource.
3. A `select!` without `biased` when one branch is shutdown.
4. `.abort()` used as a shutdown primitive rather than a last-resort kill.
5. A `JoinHandle` being awaited inside another task without a TaskTracker scope.

Most async bugs I've shipped have been one of those five. Drop-semantics-at-await is the single most important idea in tokio, and it's the one the type system doesn't help you with at all.
