# Ready-to-run diagnostic SQL

Companion to `performance-diagnosis.md`. All views below are `SYS_*`/`SVV_*` and work on
Serverless and provisioned. Times are microseconds. Replace `:qid` etc. by hand (these are
placeholders, not bind variables). Non-superusers see only their own queries unless granted
`sys:monitor`.

## Find the query

```sql
SELECT query_id, user_id, status, start_time, elapsed_time, result_cache_hit,
       LEFT(query_text, 200) AS sql_head
FROM sys_query_history
WHERE start_time >= DATEADD(hour, -24, GETDATE())
  AND query_text ILIKE '%<distinctive snippet>%'
  AND query_text NOT ILIKE '%sys_query_history%'
ORDER BY elapsed_time DESC
LIMIT 20;
```

Tip: tag your own queries with a comment (`/* report:dt75 */`) so they're easy to find later.

## 1. Where did the time go?

```sql
SELECT query_id, status, start_time, service_class_id, result_cache_hit,
       elapsed_time / 1e6                                         AS elapsed_s,
       ROUND(100.0 * queue_time     / NULLIF(elapsed_time, 0), 1) AS pct_queue,
       ROUND(100.0 * planning_time  / NULLIF(elapsed_time, 0), 1) AS pct_plan,
       ROUND(100.0 * compile_time   / NULLIF(elapsed_time, 0), 1) AS pct_compile,
       ROUND(100.0 * lock_wait_time / NULLIF(elapsed_time, 0), 1) AS pct_lock,
       ROUND(100.0 * execution_time / NULLIF(elapsed_time, 0), 1) AS pct_exec,
       user_query_hash, generic_query_hash, redshift_version
FROM sys_query_history
WHERE query_id IN (:fast_qid, :slow_qid);
```

## 2. Slowest segments, then their steps

```sql
-- Segments
SELECT child_query_sequence, segment_id, duration / 1e6 AS seg_s, time_skewness,
       blocks_read, spilled_block_local_disk, spilled_block_remote_disk
FROM sys_query_detail
WHERE query_id = :qid AND metrics_level = 'segment'
ORDER BY duration DESC
LIMIT 10;

-- Steps inside chosen segments, labelled with the plan operator and its estimate
SELECT d.child_query_sequence, d.segment_id, d.step_id, d.step_name, d.table_name,
       d.input_rows, d.output_rows, d.data_skewness, d.alert,
       e.plan_node                                   -- includes rows= estimate
FROM sys_query_detail d
LEFT JOIN sys_query_explain e
  ON e.query_id = d.query_id
 AND e.child_query_sequence = d.child_query_sequence
 AND e.plan_node_id = d.plan_node_id
WHERE d.query_id = :qid AND d.metrics_level = 'step'
  AND d.child_query_sequence = :cqs AND d.segment_id IN (:seg_ids)
ORDER BY d.segment_id, d.output_rows DESC;
```

## 3. The executed plan

```sql
SELECT child_query_sequence, plan_node_id, plan_parent_id, plan_node, plan_info
FROM sys_query_explain
WHERE query_id = :qid
ORDER BY child_query_sequence, plan_node_id;
```

Look for `DS_BCAST_INNER` / `DS_DIST_BOTH` / `Nested Loop` and a
`----- Tables missing statistics -----` node.

### Did the plan shape change? (normalized plan hash)

```sql
SELECT query_id, child_query_sequence,
       MD5(LISTAGG(
         REGEXP_REPLACE(
           REGEXP_REPLACE(
             REGEXP_REPLACE(plan_node || '|' || COALESCE(plan_info, ''),
                            'volt_[a-z0-9_]+', 'volt_tt'),                    -- temp names
             'cost=[0-9.]+\.\.[0-9.]+|rows=[0-9]+|width=[0-9]+', ''),        -- estimates
           '''[^'']*''|[[:<:]][0-9]+([.][0-9]+)?[[:>:]]', '?'),               -- literals
         '~') WITHIN GROUP (ORDER BY plan_node_id)) AS plan_hash
FROM sys_query_explain
WHERE query_id IN (:fast_qid, :slow_qid) AND plan_node NOT LIKE '-----%'
GROUP BY query_id, child_query_sequence
ORDER BY child_query_sequence, query_id;
```

Equal hashes → shape unchanged (look at data volume, stats, sort decay, concurrency).
Different → compare the two trees by walking `plan_parent_id`; node ids shift when the shape
changes, so don't match nodes by id.

## 4. Table health (needs sys:monitor or superuser)

```sql
SELECT "schema", "table", diststyle, sortkey1, tbl_rows,
       tbl_rows - estimated_visible_rows AS ghost_rows,
       unsorted, vacuum_sort_benefit, stats_off, skew_rows
FROM svv_table_info
WHERE "schema" = '<schema>' AND "table" IN ('<t1>', '<t2>')
ORDER BY stats_off DESC;
```

Without access: `SHOW TABLE <schema>.<table>;` gives dist/sort keys from the DDL.

## 5. What changed between two runs

```sql
-- ANALYZE (manual or auto) on tables the slow query read
SELECT table_name, is_automatic, status, start_time, last_analyze_time
FROM sys_analyze_history
WHERE start_time BETWEEN '<fast_run_start>' AND '<slow_run_start>'
  AND table_id IN (SELECT table_id FROM sys_query_detail
                   WHERE query_id = :slow_qid AND TRIM(table_name) <> '');

-- Automatic dist/sort changes
SELECT event_time, table_id, TRIM(alter_table_type) AS change, TRIM(alter_from) AS was
FROM sys_auto_table_optimization
WHERE status = 'Complete'
  AND event_time BETWEEN '<fast_run_start>' AND '<slow_run_start>';

-- Manual DDL/CTAS mentioning a table (or a view the query uses)
SELECT query_id, start_time, query_type, LEFT(query_text, 300) AS ddl
FROM sys_query_history
WHERE query_type IN ('DDL', 'CTAS')
  AND start_time BETWEEN '<fast_run_start>' AND '<slow_run_start>'
  AND query_text ILIKE '%<table_or_view>%'
ORDER BY start_time DESC;

-- Pending Automatic Table Optimization recommendations
SELECT type, "database", table_id, ddl, auto_eligible
FROM svv_alter_table_recommendations;
```

## 6. Queueing and locks

```sql
-- What ran alongside the slow query (candidates it queued behind)
WITH t AS (SELECT start_time, end_time FROM sys_query_history WHERE query_id = :qid)
SELECT h.query_id, h.user_id, h.service_class_id, h.queue_time / 1e6 AS queued_s,
       h.execution_time / 1e6 AS exec_s, LEFT(h.query_text, 150) AS sql_head
FROM sys_query_history h, t
WHERE h.query_id <> :qid
  AND h.start_time <= t.end_time
  AND (h.end_time IS NULL OR h.end_time >= t.start_time)
ORDER BY h.execution_time DESC
LIMIT 20;

-- Live lock waits right now (granted = false are waiters)
SELECT txn_owner, xid, pid, txn_start, lock_mode, relation, granted
FROM svv_transactions
WHERE relation IN (SELECT relation FROM svv_transactions WHERE granted = false)
ORDER BY relation, granted DESC, txn_start;
```

## 7. Result-cache behaviour for a recurring query

```sql
SELECT query_id, start_time, result_cache_hit, elapsed_time / 1e6 AS s
FROM sys_query_history
WHERE user_query_hash = '<hash>'
  AND start_time >= DATEADD(day, -7, GETDATE())
ORDER BY start_time;
```

A miss after a run of hits usually means a base table changed (or the query uses `GETDATE()`
and never hits).

## 8. Stored procedures: which inner statement is slow

```sql
-- 1) the CALL row: its session and time window
SELECT query_id, session_id, start_time, end_time, elapsed_time
FROM sys_query_history
WHERE query_text ILIKE 'call %<proc_name>%'
ORDER BY start_time DESC LIMIT 5;

-- 2) statements in that session inside the window (not by transaction_id:
--    explicit transactions over-capture, internal COMMITs under-capture)
SELECT query_id, elapsed_time / 1e6 AS s, LEFT(query_text, 200) AS sql_head
FROM sys_query_history
WHERE session_id = :session_id
  AND start_time >= '<call_start>' AND start_time < '<call_end>'
  AND query_id <> :call_qid
ORDER BY elapsed_time DESC;
```
