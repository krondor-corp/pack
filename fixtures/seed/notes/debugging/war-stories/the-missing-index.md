# The missing index

related: {{REF:/notes/postgres/tuning-recipes.md}}

It was a Tuesday. I remember because I'd just refilled coffee and opened the laptop to a Slack message that said "checkout is slow" with three question marks. Three question marks is worse than an alert — it means someone noticed before the monitors did, which means the monitors were measuring the wrong thing.

The service in question was the order pipeline. Normal p50 on the hot endpoint was 38ms, p99 around 140ms. When I looked at Grafana it was p50 1.8s, p99 timing out at our 30s gateway limit. Requests were still completing, mostly, but the pool was saturated and everything downstream was backing up.

First hypothesis, the obvious one: connection pool exhaustion. I checked `pg_stat_activity` — plenty of idle connections, no waiters. The pool was fine. The app's internal metrics showed connection checkout taking 0.2ms. That's not the problem.

Second hypothesis: a bad deploy had rolled out a query plan change. We'd shipped the previous evening. I pulled `pg_stat_statements` ordered by `total_exec_time DESC` and the top entry was a query I knew well:

```sql
SELECT * FROM order_items
WHERE order_id = $1
  AND fulfillment_status = 'pending'
ORDER BY created_at DESC;
```

`total_exec_time` was a number with eleven digits in it. `mean_exec_time` was 2100ms. Calls: around 50k in the last hour. Something was very wrong with that query.

I grabbed a live value of `order_id` out of the logs and ran it through `EXPLAIN (ANALYZE, BUFFERS)`:

```
Sort  (cost=... rows=42 width=...)
  Sort Key: created_at DESC
  ->  Seq Scan on order_items  (actual rows=43 loops=1)
        Filter: ((order_id = '...') AND (fulfillment_status = 'pending'))
        Rows Removed by Filter: 3127841
        Buffers: shared read=48291
Planning Time: 0.2 ms
Execution Time: 2047 ms
```

Sequential scan. On a 3.1-million-row table. To return 43 rows. Reading 48,000 buffers from disk to find them.

I stared at that output for about ten seconds before the obvious thing clicked: `order_items` did not have an index on `order_id`. It had an index on `(order_id, line_number)` — a composite primary key — but at some point during a migration we'd replaced that PK with a synthetic UUID, and the implicit index on `order_id` as the leading column of the old PK had gone with it. The new schema had a unique index on `id`, a btree on `sku`, an index on `(created_at)` for reporting, and nothing — *nothing* — on `order_id`.

The app had been running fine for weeks because `order_items` had been small. We'd just finished a backfill that weekend that 10x'd its row count. The query had been a seq scan the whole time, just on a small table, taking single-digit milliseconds. Monday's traffic had pushed the table past whatever threshold made the scan actually hurt, and Tuesday morning was the first time it mattered.

The fix was one line:

```sql
CREATE INDEX CONCURRENTLY order_items_order_id_idx ON order_items (order_id);
```

I ran that in a psql session. `CONCURRENTLY` so it wouldn't block writes. It took about four minutes to build. The second it finished, p50 dropped back to 40ms. p99 came down over the next minute as the saturated workers finished their backlogs. The checkout worked again. The Slack thread got a thumbs-up.

Total time from first question mark to fix: about 25 minutes. Most of it spent on the wrong hypotheses.

## The post-mortem question that mattered

The fix is not interesting. `CREATE INDEX` when the explain says `Seq Scan` — any Postgres-literate engineer does this in their sleep. What was interesting was the post-mortem question: how did this ship?

The migration that dropped the old PK and added the synthetic `id` was reviewed by three people, including me. It was a clean migration, well-commented, did the right thing for the stated goal (move to opaque IDs so we could shard later). None of us noticed that we had just removed the only index that served the hot read path of the most-called endpoint in the service.

Why didn't we notice?

Because the migration diff didn't show the query. The query lived in `src/orders/fulfillment.rs`, forty files away from the migration. Nobody on the review thread opened that file. The migration's test suite ran against a seeded database with maybe 1000 rows per table, where seq scan is indistinguishable from index scan. Staging had similarly tiny data. We caught nothing because the tools we use to catch things were not looking at this kind of problem.

The institutional fix I pushed for: every migration that drops or replaces an index must link to the query plans it affects. We added a checklist item. I don't know if we'll still be doing it a year from now. What I do trust is the individual habit I changed:

**Before shipping any schema change, run `EXPLAIN` against prod-shape data for every query that touches the affected table.** Not staging data. Prod-shape — either a restored snapshot or a dedicated shape-match fixture. The cost of that habit is 15 minutes per migration. The cost of not having it was one incident of around 40 minutes of degraded checkout and an unknown number of abandoned carts.

The rule I wrote in my notebook that afternoon: *every query has an index behind it or it is a future incident*. There is no third option. If you can't point to the index, the query is a seq scan, and the only question is how many rows it takes before someone notices.

Recipes for catching this kind of thing before it bites live in {{REF:/notes/postgres/tuning-recipes.md}} — the unused-indexes query runs nightly in our ops dashboard now, and its mirror image (tables-without-indexes-on-foreign-keys) runs pre-deploy on any schema change. Neither of those would have caught this particular case cleanly, because `order_id` wasn't a foreign key in the new schema — it was just a column we queried on constantly. Which brings me to the refinement of the rule:

*Every column in a WHERE clause of a hot query has an index behind it, whether or not the schema considers it a foreign key.*

The schema doesn't know what's hot. You do.
