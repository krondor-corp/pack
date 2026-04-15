# The Service trait pattern

I used to write Axum apps where `main.rs` was a pile of `tokio::spawn` calls. Start the HTTP server, spawn the background worker, spawn the metrics exporter, spawn the doc-sync loop, collect their JoinHandles, `try_join_all` them, hope nothing deadlocks on shutdown. It works for about four services and then it stops working, because every service has a slightly different shape: one needs a shutdown signal, one needs a warm-up phase, one needs to drain in-flight requests, one wants to return a handle so tests can poke at it.

So I factored it out. Every long-running component in this codebase now implements the same trait:

```rust
pub trait Service: Send + Sync + 'static {
    type Handle: ShutdownHandle;

    async fn run(
        self,
        state: AppState,
        shutdown_rx: watch::Receiver<bool>,
    ) -> Result<Self::Handle, ServiceError>;

    fn spawn(self, state: AppState, shutdown_rx: watch::Receiver<bool>)
        -> tokio::task::JoinHandle<Result<Self::Handle, ServiceError>>
    where
        Self: Sized,
    {
        tokio::spawn(async move { self.run(state, shutdown_rx).await })
    }
}
```

The `spawn` default is the whole point. Every service gets a uniform "go run in the background" story for free, and the trait bound is narrow enough that I can write combinators like `spawn_all(&[Box<dyn Service>])` if I want.

`HttpServer`, `TaskWorker`, `DocSyncManager`, and the SSE broadcaster all implement this. Each returns a typed `ShutdownHandle` — for `HttpServer` it's a `bound_addr: SocketAddr` plus a `drained: oneshot::Receiver<()>`, for `TaskWorker` it's `queue_depth_metric: Arc<AtomicUsize>`. The handle is the public API for "what can the rest of the system ask of this service while it runs." It forces me to think about observability up front instead of bolting it on.

## Why this beats sprinkled spawns

Three concrete reasons, in order of how often I feel them:

**Shutdown is a fan-out, not a fan-in.** The `shutdown_rx: watch::Receiver<bool>` is a clone of a single `watch::Sender<bool>` owned by `main`. When main flips it to `true` (on SIGTERM, SIGINT, or a health-check-failed trip), every service observes the change at its next select point, initiates its own shutdown logic, and returns. Main doesn't need to know how any individual service drains. It just waits for the join handles to resolve, with a hard timeout.

```rust
let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
let http = HttpServer::new(cfg).spawn(state.clone(), shutdown_rx.clone());
let worker = TaskWorker::new().spawn(state.clone(), shutdown_rx.clone());
let sync = DocSyncManager::new().spawn(state.clone(), shutdown_rx.clone());

signals::wait_for_term().await;
shutdown_tx.send(true).ok();

let deadline = Duration::from_secs(30);
let _ = tokio::time::timeout(deadline, futures::future::try_join3(http, worker, sync)).await;
```

That's the entire shutdown path in main. Every service defines its own draining; main just fires the starter pistol.

**Services are testable without a runtime scaffold.** In tests I can construct a `TaskWorker`, hand it a fake `AppState`, call `.run(...)` directly, and drive it. Because `run` takes ownership of self, I know the service can't be reused after shutdown — the type system enforces the lifecycle. No more "did I call `.stop()` before dropping this?" ambiguity.

**Services can declare their dependencies.** `AppState` is the seam. If `TaskWorker` needs the `EventBus`, it pulls it out of state in `run`. If I add a new dependency, I add it to `AppState` once, and every service that wants it picks it up. This is not sophisticated DI, it's just "one struct full of Arcs", but it works.

## The watch channel detail

I've tried three primitives for shutdown broadcast: `tokio::sync::broadcast`, a `CancellationToken` from tokio-util, and `tokio::sync::watch`. I've settled on watch.

Broadcast has the wrong semantics — it's a stream of events, but shutdown is a latched state. A service that subscribed late would miss the event. Watch keeps the current value and gives every new subscriber the latest, so you can clone the receiver at any point during startup and it'll still see shutdown if it already happened.

CancellationToken is nice but I find the ergonomics clash with `select!` when you also want to react to other sources of "time to exit" (deadline, health-check failure, upstream error). Watch composes with select cleanly because `changed()` is just another future.

## The gotcha I hit

The one that cost me a day: I had a service whose `run` body looked like

```rust
loop {
    tokio::select! {
        _ = shutdown_rx.changed() => break,
        item = next_item() => process(item).await,
    }
}
```

`process(item)` internally did its own `tokio::select!` on a per-item timeout, but didn't include the shutdown receiver. So if shutdown fired *while* `process` was running, the outer loop was blocked waiting for `process` to finish, and `process` would happily wait up to its full timeout. On a heavy day, drain took 90 seconds instead of the 2 seconds I'd promised the load balancer.

The fix was to pass `shutdown_rx` into `process` and include it in the inner select. Which means the rule is: **every nested await tower in a Service needs access to the shutdown receiver, or it needs to be bounded by a small deadline.** No exceptions. If a helper function awaits anything that could block for longer than your drain budget, it takes a `&mut watch::Receiver<bool>` or it's wrong.

This is the kind of thing that a `Service` trait doesn't catch for you — it's a discipline you have to apply below the trait boundary. But having the trait at least makes it visible where shutdown enters the system, so when I review a service I know exactly which function to trace from.

The trait is not magic. It's a cattle-grid: it forces every service to answer the same four questions (how do you start, how do you stop, what do you expose, what do you need) in the same shape. That shape is the whole value.
