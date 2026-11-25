# Diagnosing a slow (or newly slow) query

Find **where the time went** before changing anything. Most wrong fixes — adding a
distkey, rewriting SQL, running VACUUM — come from skipping this step. Ready-to-run SQL for
each step is in `diagnostic-queries.md`.

## Contents
1. Triage: decompose elapsed time
2. Branch by bucket
3. Execution: reading actuals in SYS_QUERY_DETAIL
4. Plan problems: movement, join type, fan-out
5. Statistics and estimates
6. Skew and spill
7. "It used to be fast": what moved?
8. Permissions you need

## 1. Triage

`SYS_QUERY_HISTORY` (Serverless and provisioned) splits each query's `elapsed_time` into
buckets, all in **microseconds**: `queue_time`, `planning_time`, `compile_time`,
`lock_wait_time`, `execution_time`. They are attribution hints, not a disjoint sum. Also
look at `result_cache_hit` (a hit means no real work happened — never use it as a
baseline) and the query hashes (`user_query_hash` = same text incl. literals,
`generic_query_hash` = same text ignoring literals).

When comparing a fast and a slow run, make sure they are the same statement, both cache
misses, and see **which bucket grew**.

## 2. Branch by bucket

| Dominant bucket | Meaning | Next step |
|---|---|---|
| `queue_time` | Waited for a slot/memory behind other work | Find the concurrent long-runners and tune *them*; configuration levers (Auto WLM, concurrency scaling, SQA, queue split, Serverless capacity) are the admin's call — see `admin-brief.md` |
| `compile_time` | First run of a new plan shape (or after a patch) | Rerun; should vanish. If it persists, it's not compile |
| `planning_time` | Big join search space / catalog work | Simplify (fewer joins per statement, stage intermediates); no deeper public telemetry |
| `lock_wait_time` | Blocked by another transaction (DDL, writes, VACUUM) | Find overlapping transactions; schedule DDL away from reads |
| `execution_time` | Real work | §3–§7 |

## 3. Execution: reading actuals

`SYS_QUERY_DETAIL` has one row per segment and per step of a query. Some metrics live only
on segment rows (`blocks_read`, `spilled_block_local_disk`, `spilled_block_remote_disk`),
others only on step rows (`input_rows`, `output_rows`, `data_skewness`, `alert`), and
`duration`/`time_skewness` are segment values copied onto steps. Work in two passes:

1. Rank **segments** by `duration`; note spill and blocks read.
2. Inside the slowest segments, rank **steps** by `output_rows`; read `step_name` (`scan`,
   `hashjoin`, `nestloop`, `broadcast`, `distribute`, `aggr`, `sort`), `table_name`, and
   `alert` (missing statistics, nested loop, large broadcast).

`SYS_QUERY_DETAIL.plan_node_id` joins to `SYS_QUERY_EXPLAIN` (`query_id`,
`child_query_sequence`, `plan_node_id`) to label each step with its plan operator and the
planner's `rows=` estimate — estimate vs actual side by side.

## 4. Plan problems

- **Data movement:** `DS_BCAST_INNER` of a large table, `DS_DIST_BOTH`, `DS_DIST_ALL_INNER`
  (see the label table in `query-authoring.md` §3). Fix by joining on the distkey, shrinking
  the moving side first, or (if you own the tables) aligning `DISTKEY`s / `ALL` for small dims.
- **Nested loop on an equi-join:** a missing or mistyped join condition; huge estimated cost.
- **Join fan-out:** a join step's `output_rows` far exceeds both its inputs and the final
  result. Find the culprit by adding joins one at a time with `COUNT(*)`; fix by
  pre-aggregating/deduping the many side (`query-authoring.md` §4).
- **Functions on join keys** (in the SQL *or inside a view it reads*): check the join
  condition in `SYS_QUERY_EXPLAIN.plan_info` (`Hash Cond`), not just the SQL text.

## 5. Statistics and estimates

- Planner estimate ≪ or ≫ actual on a scan → stale or missing stats. Check
  `SVV_TABLE_INFO.stats_off` (0 fresh … 100 stale) for **every** table the query reads, and
  `SYS_ANALYZE_HISTORY` to see whether auto-analyze already ran (`Skipped` is normal).
- Fix: `ANALYZE schema.table;` (only if you own it / have rights). `ANALYZE`, not `VACUUM`,
  refreshes statistics.
- Not every gap is stale stats: hash joins can apply a runtime (Bloom) filter inside the
  probe-side scan, so its actual `output_rows` is far below the estimate with fresh stats.
- Very wide VARCHAR columns are skipped by `ANALYZE`; their width is guessed from the
  declaration (see `table-design.md` §4).

## 6. Skew and spill

- **Table skew:** `SVV_TABLE_INFO.skew_rows` (max/min rows per slice) high → poor distkey.
- **Runtime skew:** `SYS_QUERY_DETAIL.data_skewness` / `time_skewness` high on a step/segment
  while the tables are even → a redistribution concentrated rows (skewed join key values,
  e.g. one huge customer, many NULL keys). Filter/handle the hot key separately or join on a
  better key.
- Adding nodes/RPUs fixes neither — the hot slice stays hot.
- **Spill** (`spilled_block_*` on a segment) means the step's working set exceeded its grant.
  It's a symptom: reduce rows/columns into the step, remove fan-out, refresh stats (low
  estimates → small grants), right-size wide columns. Some spill on big sorts is normal.

## 7. "It used to be fast" — what moved?

Same SQL (hash unchanged), slower now:

1. **Cache**: was the fast run a cache hit?
2. **Bucket**: queue/lock (environment) or execution (work)?
3. **Plan shape**: compare the fast and slow plans from `SYS_QUERY_EXPLAIN`. Normalize away
   literals and `cost=/rows=/width=` before comparing (`diagnostic-queries.md` has a hash
   query). Different shape → find the subtree that changed (a `DS_DIST_NONE` turned into a
   broadcast, a hash join into a nested loop).
4. **If the shape changed, why**: an `ANALYZE` between runs (`SYS_ANALYZE_HISTORY`), table
   growth crossing a cost threshold (scan `rows=` estimate differs), an automatic or manual
   dist/sort change (`SYS_AUTO_TABLE_OPTIMIZATION`, DDL in `SYS_QUERY_HISTORY`), or a view
   redefinition.
5. **If the shape didn't change**: more input rows (compare scan steps' `input_rows`), wider
   literal ranges, sort order decay (`blocks_read` up with similar `input_rows`;
   `SVV_TABLE_INFO.unsorted`, `vacuum_sort_benefit`), new duplicate keys (intermediate
   `output_rows` up), or heavier concurrent load.
6. Only after all that, a version change (`redshift_version` in `SYS_QUERY_HISTORY`) that
   coincides with many unrelated queries regressing → escalate to AWS Support with the
   bucket breakdown, query ids and versions.

## 8. Permissions you need

Non-superusers see only their own rows in most `SYS_*` views, and some views
(`SVV_TABLE_INFO`, `SYS_ANALYZE_HISTORY`, `SYS_AUTO_TABLE_OPTIMIZATION`) are denied outright.
The `sys:monitor` role lifts both; `GRANT SELECT ON <view>` fixes one view's denial but not
the own-rows filter. `SHOW TABLE` and `EXPLAIN` work without it.
