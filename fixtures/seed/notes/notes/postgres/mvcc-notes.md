# MVCC, from the bottom up

related: {{REF:/notes/postgres/tuning-recipes.md}}, {{REF:/debugging/war-stories/the-missing-index.md}}

Every Postgres row has two hidden system columns that drive the entire concurrency model: `xmin` and `xmax`. If you understand those two numbers, you understand MVCC. If you don't, you will eventually be surprised by something Postgres does and you won't know why.

You can see them directly. They aren't in `SELECT *` but they're always there:

```sql
SELECT xmin, xmax, ctid, id, balance_cents
FROM accounts
WHERE id = 'a3f1...';
```

`xmin` is the transaction ID (XID) that inserted this row version. `xmax` is the transaction ID that deleted (or updated) it — zero if the row is still live. `ctid` is the physical location: `(block_number, item_number)`. UPDATE in Postgres is not in-place; it's insert-a-new-version plus set-xmax-on-the-old. That's what "MVCC" means concretely: multiple versions of the same logical row coexist in the heap, distinguished by xmin/xmax, and each transaction sees exactly the versions that were committed before its snapshot started and not deleted before its snapshot started.

## How visibility actually works

When a transaction begins (more precisely, when it takes its snapshot — for `READ COMMITTED` that's at each statement, for `REPEATABLE READ` or `SERIALIZABLE` that's at first query), Postgres records:

- `xmin_snapshot`: transactions committed before this XID are visible
- `xmax_snapshot`: transactions with this XID or higher are not yet visible
- `xip_list`: transactions that were in-flight at snapshot time (not visible even if they commit later)

For each row version, Postgres checks: is `row.xmin` committed and visible to my snapshot? Is `row.xmax` zero, or committed but not visible to my snapshot? If yes to both in the right combination, the row is visible. If not, it's ignored. This check is cheap in the common case and can be expensive when there's a lot of in-flight work — which is one reason long-running transactions hurt.

A nice consequence: readers and writers don't block each other. A writer creates new row versions; a reader looks at the ones its snapshot says are live. No shared lock on rows for read queries. This is why Postgres can handle "report running for 40 minutes while the app keeps writing" without falling over — at least in terms of blocking. It doesn't mean it's free.

## SELECT FOR UPDATE, and why it still doesn't block readers

`SELECT ... FOR UPDATE` takes a *row-level lock* on the versions it returns. This prevents other writers from updating or deleting them concurrently. But a plain `SELECT` on the same rows doesn't care — it reads its snapshot's visible version, and that version is not affected by the row lock. The lock is on the logical row for the purpose of future writes, not on its visibility.

The upshot: `FOR UPDATE` serializes writers against each other while still letting analytics queries run. This is usually what you want. The trap is when people reach for `FOR UPDATE` thinking they're getting strong consistency; what they're getting is write-ordering. If you need "nobody sees this row while I'm working on it," you need `SERIALIZABLE` isolation plus the serialization-failure retry loop, not a row lock.

## The real cost of long transactions

Every heap tuple version has to stick around as long as *some* snapshot could still need it. Postgres tracks the oldest active XID cluster-wide (`pg_stat_activity.backend_xmin`, aggregated). Any row version whose xmax is older than that XID is "dead" in the sense that no current snapshot can see it. `VACUUM` reclaims those.

If you have a transaction open for two hours — maybe a report, maybe a Rails console someone forgot about, maybe a broken poller that BEGINs and never COMMITs — the oldest-xmin watermark is pinned to when that transaction started. Every row that was updated or deleted in those two hours across the entire database is now un-vacuumable. Dead tuples accumulate. Tables bloat. Indexes bloat worse. Sequential scans get slower. Autovacuum runs, does nothing, goes back to sleep.

I once had a `pg_stat_statements` query show a table was 60% dead tuples because a nightly analytics job had started taking 8 hours instead of 4, and nobody noticed because the dashboard it fed was still rendering. The table in question was getting ~100k updates/hour. That's 800k dead tuples that couldn't be cleaned up, on a 3M-row table. The knock-on effects were ugly — see {{REF:/debugging/war-stories/the-missing-index.md}} for a related incident.

Recipes for hunting this live in {{REF:/notes/postgres/tuning-recipes.md}} (the `pg_stat_activity` query with `state = 'idle in transaction'` and the backend-xmin query are the ones I start with).

## "snapshot too old"

There's an obscure error, `snapshot too old`, that only fires if you've configured `old_snapshot_threshold` (off by default). It's Postgres saying "your transaction's snapshot is older than the threshold and we've already vacuumed data it would have needed — your query cannot proceed." Most installs don't enable this because it's a footgun; you'd rather have bloat than random query failures. But it's worth knowing the feature exists, because if you see that error, it's not a bug — it's the DBA's choice.

## Txid wraparound

XIDs are 32 bits. Postgres uses a modular-comparison trick: "visible" is "falls in the older half of the 2^32 space relative to my XID." To make this work, Postgres freezes old tuples (rewrites their xmin to a special `FrozenXID` that's always visible) before the wraparound point. Autovacuum does this. If autovacuum is blocked (by long transactions, or by a DBA who disabled it "just for a bit"), you approach the wraparound limit, and Postgres will *refuse new writes* to protect the database. This has taken down large installs. The countdown is visible in `pg_database.datfrozenxid`; the distance to emergency shutdown is `2^31 - age(datfrozenxid)`.

If you only remember one thing from this note: **vacuum is not optional and long transactions are expensive, and both of those facts trace back to xmin/xmax.**

## Practical instincts I've built

- Never hold a transaction open across an external HTTP call. Commit, call, reconcile.
- Treat `idle in transaction` sessions as incidents. Set `idle_in_transaction_session_timeout` to a small value (5 minutes is usually safe).
- When a write-heavy table starts slowing down for no obvious reason, check dead-tuple ratio before checking query plans. `pg_stat_user_tables.n_dead_tup / (n_dead_tup + n_live_tup)` above 20% is a smell.
- Use `REPEATABLE READ` deliberately, not by default. Default is `READ COMMITTED` for a reason — each statement gets a fresh snapshot, which keeps snapshots short.
- `EXPLAIN (ANALYZE, BUFFERS)` shows you if heap fetches are dominating — that's often bloat making the index worse than it should be.

The model is dense but small. Two columns, a snapshot, a visibility rule. The behavior that emerges from those is most of what "Postgres is fast and Postgres is weird" means.
