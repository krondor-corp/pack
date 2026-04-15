# Postgres tuning recipes

Short things I reach for when something is on fire or about to be. Not a tutorial. Each one stands alone.

## Find bloated tables fast

The `pgstattuple` extension is the ground truth, but it's expensive. For a first pass:

```sql
SELECT schemaname, relname,
       n_live_tup, n_dead_tup,
       round(100.0 * n_dead_tup / NULLIF(n_live_tup + n_dead_tup, 0), 1) AS pct_dead,
       last_autovacuum
FROM pg_stat_user_tables
WHERE n_live_tup + n_dead_tup > 10000
ORDER BY pct_dead DESC NULLS LAST
LIMIT 20;
```

Anything over 20% dead is worth looking at. Over 40% and autovacuum is losing — check for long-running transactions blocking it.

## Find unused indexes

Indexes cost write throughput. If they're not pulling their weight on reads, drop them.

```sql
SELECT schemaname, relname, indexrelname,
       idx_scan, idx_tup_read, pg_size_pretty(pg_relation_size(indexrelid)) AS size
FROM pg_stat_user_indexes
WHERE idx_scan < 50
  AND pg_relation_size(indexrelid) > 10 * 1024 * 1024
ORDER BY pg_relation_size(indexrelid) DESC;
```

Caveat: reset stats (`pg_stat_reset`) before trusting this, and wait at least a week covering a full business cycle. An index used only at month-end will look unused for 29 days.

## pg_stat_statements setup

If this isn't installed, install it before you need it. In `postgresql.conf`:

```
shared_preload_libraries = 'pg_stat_statements'
pg_stat_statements.track = all
pg_stat_statements.max = 10000
```

Then `CREATE EXTENSION pg_stat_statements;` in each database. To find slow queries by total time (not mean — total, because 10,000 cheap calls can beat one expensive call):

```sql
SELECT round(total_exec_time::numeric, 0) AS total_ms,
       calls,
       round(mean_exec_time::numeric, 2) AS mean_ms,
       left(query, 100) AS q
FROM pg_stat_statements
ORDER BY total_exec_time DESC
LIMIT 20;
```

## Sizing work_mem

`work_mem` is per-sort-per-query, not global. A single query with 3 hash joins and 2 sorts can use 5×`work_mem`. 200 connections × 5 operations × 64MB = 64GB potentially allocated.

Start with 16MB, raise only if `EXPLAIN (ANALYZE, BUFFERS)` shows `external merge Disk:` in sorts for queries you care about. Prefer raising per-session (`SET LOCAL work_mem = '256MB'`) in batch jobs over raising the global default.

## Autovacuum tuning per-table

The default autovacuum thresholds (`autovacuum_vacuum_scale_factor = 0.2`) mean a 10M-row table waits for 2M dead tuples before vacuuming. That's usually too lazy.

```sql
ALTER TABLE events SET (
  autovacuum_vacuum_scale_factor = 0.02,
  autovacuum_analyze_scale_factor = 0.01,
  autovacuum_vacuum_cost_limit = 2000
);
```

Raise `cost_limit` (default 200) if autovacuum can't keep up. Lower `scale_factor` for high-churn tables so they vacuum more frequently.

## Partitioning smoke test

Before partitioning a table, verify it actually has the shape you think. For a time-series candidate:

```sql
SELECT date_trunc('month', created_at) AS month,
       count(*),
       pg_size_pretty(sum(pg_column_size(t))) AS approx_size
FROM events t
GROUP BY 1 ORDER BY 1;
```

If the distribution is lumpy (one month is 10× another), range partitioning by month still works but you'll want different retention per partition. If queries don't filter by `created_at`, partitioning will hurt, not help.

## Hunt long transactions

The single most important query to have in muscle memory:

```sql
SELECT pid, usename, application_name, state,
       now() - xact_start AS xact_age,
       now() - query_start AS query_age,
       left(query, 200)
FROM pg_stat_activity
WHERE state <> 'idle'
  AND xact_start < now() - interval '5 minutes'
ORDER BY xact_age DESC;
```

`state = 'idle in transaction'` with a long `xact_age` is the worst case — session has a BEGIN open and isn't doing anything. Kill with `SELECT pg_terminate_backend(pid);`. Set `idle_in_transaction_session_timeout = '5min'` in `postgresql.conf` so it doesn't happen again.

## Lock wait inspection

When writes are piling up, find who's blocking whom:

```sql
SELECT blocked.pid AS blocked_pid,
       blocking.pid AS blocking_pid,
       blocked.query AS blocked_query,
       blocking.query AS blocking_query,
       now() - blocked.query_start AS waited_for
FROM pg_stat_activity blocked
JOIN pg_stat_activity blocking
  ON blocking.pid = ANY(pg_blocking_pids(blocked.pid))
WHERE blocked.wait_event_type = 'Lock';
```

`pg_blocking_pids` was added in 9.6 and remains underused. The blocking query might itself be waiting on another — chase the chain.

## Reading EXPLAIN (ANALYZE, BUFFERS)

`EXPLAIN (ANALYZE, BUFFERS)` is the only form worth running. ANALYZE executes the query and gives actual timings. BUFFERS shows shared/local/temp buffer hits and reads, which tells you whether you're I/O-bound.

Look for:

- `rows=X` (estimated) vs `rows=Y` (actual) off by more than 10× — planner is guessing wrong, `ANALYZE` the table.
- `Seq Scan` on tables with more than ~10k rows when you expected an index — missing or unusable index (type mismatch, function wrapping the column, etc.).
- `shared read=N` large — cold cache, reading from disk. Re-run to see warm numbers.
- `Rows Removed by Filter: N` where N is large — index returns too many rows and they're filtered after. Consider a composite or partial index.

## Reset stats when you change something

After a tuning change, `SELECT pg_stat_reset();` (per-database) and `SELECT pg_stat_statements_reset();` so that "before" numbers don't poison the comparison. Do this deliberately — resetting stats in production loses history, so write down what you had first.

## Connection pooling reality check

Postgres connections are expensive (~10MB each plus the fork cost). If `max_connections` is above ~200 and you don't have a pooler, the pooler is probably the fix, not bigger hardware. PgBouncer in transaction mode works for almost everything; session mode only if you need prepared statements or `SET` across queries.

## Default_statistics_target for skewed columns

If a column has a skewed distribution (99% one value, 1% others) and the planner gets estimates wrong, raise the stats target just for that column:

```sql
ALTER TABLE orders ALTER COLUMN status SET STATISTICS 1000;
ANALYZE orders;
```

Default is 100. Raising it globally is expensive; per-column it's cheap and often fixes bad plans on enum-like columns.
