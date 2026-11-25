# Writing fast Redshift queries

How Redshift spends time, and how to write SQL that avoids spending it. Read this before
writing or reviewing any query that touches large tables.

## Contents
1. The cost model in one page
2. Read fewer blocks: columns, sort keys, zone maps
3. Move fewer rows: joins and distribution
4. Do less work: fan-out, pre-aggregation, dedup
5. Construct-by-construct guidance
6. Multi-step pipelines: CTEs, temp tables, CTAS
7. Result cache and leader node
8. EXPLAIN pre-flight checklist
9. Review checklist (for someone else's SQL)

## 1. The cost model in one page

A query runs as **segments** on every **slice** of every compute node in parallel. Time
goes, roughly in order of how often it is the culprit, into:

| Cost | What causes it | What reduces it |
|---|---|---|
| **Scanning blocks** | Each column is stored in 1 MB compressed blocks; a scan reads every block of every referenced column unless zone maps let it skip | Fewer columns; range filters on the sort key's raw column |
| **Moving rows between nodes** | A join or aggregation whose key doesn't match how rows are distributed forces redistribution or broadcast | Co-located `DISTKEY`s; joining on the distkey; small tables `ALL` |
| **Intermediate row explosion** | Joins that multiply rows (one-to-many, duplicate keys) before a `DISTINCT` or aggregate collapses them | Pre-aggregate / dedupe each side before joining |
| **Spilling to disk** | A hash/sort/aggregate whose working set exceeds its memory grant; bad estimates shrink the grant | Less data per step; fresh statistics; right-sized columns |
| **Leader-node work** | Final `ORDER BY`, large result sets returned to the client, leader-only functions | Aggregate in SQL; `UNLOAD` big extracts |

Everything below is one of these five levers.

## 2. Read fewer blocks

### Name columns, everywhere

```sql
-- Slow: reads every column of orders (30+ columns × all blocks)
SELECT * FROM public.orders WHERE created_at >= '2026-10-01';

-- Fast: reads 4 columns' blocks
SELECT id, patient_id, total_in_cents, created_at
FROM public.orders
WHERE created_at >= '2026-10-01';
```

`SELECT *` inside a CTE costs the same as at the top level if the outer query references its
columns through `*` again. Prune at the innermost level.

### Zone maps: filter on the raw column, as a range

For every block Redshift stores the min and max value of that block's column. A predicate
on a raw column lets the scan skip blocks whose range can't match — very effective on the
leading sort-key column, still useful on any column whose values correlate with load order
(e.g. `id`, `created_at` on an append-mostly table).

| Defeats skipping | Keeps skipping |
|---|---|
| `DATE_TRUNC('month', created_at) = '2026-10-01'` | `created_at >= '2026-10-01' AND created_at < '2026-11-01'` |
| `created_at::date = '2026-10-15'` | `created_at >= '2026-10-15' AND created_at < '2026-10-16'` |
| `EXTRACT(year FROM created_at) = 2026` | `created_at >= '2026-01-01' AND created_at < '2027-01-01'` |
| `TO_CHAR(created_at,'YYYY-MM') = '2026-10'` | half-open range as above |
| `COALESCE(status,'x') = 'paid'` | `status = 'paid'` |

Half-open ranges (`>= start AND < next_start`) are also *correct* for timestamps, where
`BETWEEN '2026-10-01' AND '2026-10-31'` silently drops everything after midnight on the 31st.

**Compound sort keys only help from the left.** With `SORTKEY (created_at, pharmacy_id)`, a
filter on `pharmacy_id` alone gets little benefit. Put the most selective range-filtered
column first; for time-series tables that is almost always the event timestamp.

**Unsorted regions** (rows appended since the last sort) are scanned in full. A table with
a high `unsorted` percentage loses much of the benefit — see `performance-diagnosis.md`.

### Filter early, filter on the big table

Put selective predicates on the large table directly, not only on the dimension it joins
to. The planner can push some predicates through joins, but a predicate on the fact's own
sort key is what drives block skipping:

```sql
-- Better: the date filter is on orders itself, so its scan prunes blocks
SELECT p.name, COUNT(*)
FROM public.orders o
JOIN public.pharmacies p ON p.id = o.pharmacy_id
WHERE o.created_at >= '2026-10-01' AND o.created_at < '2026-11-01'
GROUP BY p.name;
```

## 3. Move fewer rows: joins and distribution

Every table is spread across slices by its distribution style:

- `KEY (col)` — rows with the same `col` value live on the same slice.
- `ALL` — a full copy on every node (small, slow-changing dimensions).
- `EVEN` — round-robin.
- `AUTO` — Redshift chooses (starts small tables as `ALL`, may switch to `KEY`/`EVEN` as they grow).

A join is cheap (`DS_DIST_NONE`) when matching rows are already on the same slice: both
tables `KEY`-distributed on the join columns, or the inner is `ALL` (`DS_DIST_ALL_NONE`).
Otherwise Redshift moves data:

| Plan label | Means | Usually |
|---|---|---|
| `DS_DIST_NONE`, `DS_DIST_ALL_NONE` | No movement | Ideal |
| `DS_BCAST_INNER` | Inner copied to every node | Fine for a small inner; terrible for a big one |
| `DS_DIST_INNER` / `DS_DIST_OUTER` | One side redistributed on the join key | Acceptable for the smaller side |
| `DS_DIST_BOTH` | Both sides redistributed | Expensive; look for a co-location fix |
| `DS_DIST_ALL_INNER` | Inner sent to a single slice | Distribution mismatch, often serial |

You usually can't change distribution of tables you don't own, so as a query author:

- **Join on the distribution key when there's a choice.** If `orders` is `DISTKEY(patient_id)`,
  join to patient-level data on `patient_id`, not through an intermediate table keyed on
  something else.
- **Shrink the side that moves.** Redistribution cost is proportional to rows × width moved.
  Filter and project the side being redistributed or broadcast before the join.
- **Never transform join keys.** `ON LOWER(a.email) = LOWER(b.email)` or
  `ON a.id::varchar = b.ext_id` defeats co-location *and* statistics. If keys genuinely
  differ in type or form, persist a normalized column (in a CTAS/MV) and join on that.
- **Check distribution before blaming the query:**
  `SELECT "table", diststyle, sortkey1, tbl_rows, skew_rows FROM svv_table_info WHERE schema = 'public';`
  (needs `sys:monitor` or superuser; otherwise `SHOW TABLE schema.table` prints the DDL).

## 4. Do less work: fan-out, pre-aggregation, dedup

### Join fan-out is the #1 silent killer

When a one-to-many join feeds an aggregate, intermediate rows multiply — and so do
**sums**. It is both a performance and a correctness bug.

```sql
-- WRONG and slow: each order row repeats once per payment AND once per shipment,
-- so totals are inflated and the join produces payments × shipments rows per order.
SELECT o.pharmacy_id, SUM(op.amount_in_cents), COUNT(DISTINCT os.id)
FROM orders o
LEFT JOIN order_payments  op ON op.order_id = o.id
LEFT JOIN order_shipments os ON os.order_id = o.id
GROUP BY 1;

-- RIGHT and fast: collapse each child to one row per order first.
WITH pay AS (
  SELECT order_id, SUM(amount_in_cents) AS paid_cents
  FROM order_payments GROUP BY order_id
), ship AS (
  SELECT order_id, COUNT(*) AS shipments
  FROM order_shipments GROUP BY order_id
)
SELECT o.pharmacy_id, SUM(p.paid_cents) AS paid_cents, SUM(s.shipments) AS shipments
FROM orders o
LEFT JOIN pay  p ON p.order_id = o.id
LEFT JOIN ship s ON s.order_id = o.id
GROUP BY 1;
```

Also restrict each child aggregate to the parents you keep — join or semi-join it to the
filtered parent set (`WHERE order_id IN (SELECT id FROM orders WHERE created_at >= … AND
created_at < …)`), or bound it on both sides of the date range. Aggregating the whole child
table and then discarding most groups wastes the scan.

Rule: **every join in an aggregate query should be to something with one row per join key**
(a dimension, or a CTE you grouped). If you find yourself writing `COUNT(DISTINCT …)` or
`SELECT DISTINCT` to "fix" counts, there is a fan-out upstream — fix it there.

### Latest-row-per-key: QUALIFY

```sql
SELECT order_id, status, created_at
FROM order_payments
WHERE created_at >= '2026-01-01'
QUALIFY ROW_NUMBER() OVER (PARTITION BY order_id ORDER BY created_at DESC, id DESC) = 1;
```

Add a tiebreaker (`id DESC`) so the pick is deterministic. When the latest row is all you
need, `MAX(created_at)` grouped and joined back is sometimes cheaper; QUALIFY is the clear
default.

### Existence checks: semi-joins, not joins + DISTINCT

```sql
-- Patients with at least one refill request
SELECT p.id FROM patients p
WHERE EXISTS (SELECT 1 FROM refill_requests r WHERE r.patient_id = p.id);

-- Patients with none — NOT EXISTS, never NOT IN (a single NULL in the subquery makes NOT IN return no rows)
SELECT p.id FROM patients p
WHERE NOT EXISTS (SELECT 1 FROM refill_requests r WHERE r.patient_id = p.id);
```

### Distinct counts

- Several `COUNT(DISTINCT …)` on different columns in one query each need their own
  dedup pass — expensive on big tables. Ask if they are all needed.
- `APPROXIMATE COUNT(DISTINCT col)` (HyperLogLog, ~2% error) is far cheaper; fine for
  dashboards and trend lines, not for billing or reconciliation.

## 5. Construct-by-construct guidance

- **`UNION` vs `UNION ALL`:** `UNION` sorts/dedups the whole result. Use `UNION ALL` unless
  duplicates are possible *and* wrong.
- **`ORDER BY` inside CTEs/subqueries:** wasted work (and ignored). Order once, at the end, and
  only if the consumer needs it.
- **`LIMIT` with `ORDER BY`** still computes and sorts every qualifying row. `LIMIT` alone
  stops early only on simple scans. For exploration, put a time filter on the sort key first.
- **Window functions:** partitioning by the table's distribution key lets each slice work
  independently; partitioning by something else redistributes rows. `ORDER BY` inside
  `OVER` sorts each partition — keep partitions to what you need, and filter before windowing.
- **`CASE` pivots vs `PIVOT`:** both fine; `PIVOT` is shorter. Conditional aggregation is
  `SUM(CASE WHEN status = 'paid' THEN amount_in_cents END)` — there is no `FILTER`.
- **Integer math:** `cents / 100` is integer division; `AVG(int_col)` returns an integer. Use
  `cents / 100.0`, `AVG(col::DECIMAL(18,4))` or `::FLOAT8`.
- **`IN (…)` lists:** fine for dozens of literals; for thousands, load them into a temp table
  and join.
- **Cross joins / non-equi joins:** produce a Nested Loop. Correct for range joins
  (`a.ts BETWEEN b.start AND b.end`) but keep both sides tiny, or bucket the range into an
  equi-join key first (e.g. join on `DATE_TRUNC('day', ts)` *as a precomputed column*).
- **Correlated scalar subqueries in `SELECT`:** rewrite as a grouped CTE + join; the planner
  doesn't always decorrelate them well.
- **`GETDATE()`/`SYSDATE` in filters:** fine for correctness (evaluated once), but they
  disable the result cache — see §7.

## 6. Multi-step pipelines: CTEs, temp tables, CTAS

CTEs are for readability; don't assume one is computed once and reused. When an
intermediate result is **large and reused**, or the next step joins it on a different key,
materialize it with an explicit layout:

```sql
CREATE TEMP TABLE patient_orders
  DISTKEY (patient_id) SORTKEY (patient_id) AS
SELECT patient_id, COUNT(*) AS n_orders, SUM(total_in_cents) AS total_cents
FROM public.orders
WHERE created_at >= '2026-01-01'
GROUP BY patient_id;

ANALYZE patient_orders;   -- cheap on a temp table; gives the next join real estimates
```

- Choose the temp table's `DISTKEY` = the column it will be joined on next, matching the
  other side's distkey, so the next join is `DS_DIST_NONE`.
- Temp tables live for the session; on the Data API each statement may be a new session —
  use `batch-execute-statement` or a stored procedure to keep them together.
- On a read-only database (zero-ETL replica) you can still create temp tables; persistent
  tables, views and MVs must go in a writable database (see `zero-etl.md`).

## 7. Result cache and the leader node

Redshift returns a cached result (no compute) when the same SQL text runs again, the
underlying tables haven't changed, the user has access, and the query contains **no
function that must be evaluated per run** (e.g. `GETDATE()`) and no external (Spectrum)
tables. Consequences:

- Dashboards that bake a literal date range (`'2026-10-01'`) hit the cache on refresh;
  ones computing `DATEADD(day,-30,GETDATE())` never do. Let the BI tool pass literals when
  caching matters.
- Benchmarking: a fast second run may be a cache hit. Check `result_cache_hit` in
  `SYS_QUERY_HISTORY` or `SET enable_result_cache_for_session TO off;`.

The leader node plans, compiles, does the final merge/sort, and returns rows to the client.
Pulling millions of rows through a SQL client or the Data API is slow and memory-heavy;
aggregate further, or `UNLOAD` to S3 (Parquet) for extracts.

## 8. EXPLAIN pre-flight checklist

Run `EXPLAIN <query>;` before running anything heavy and check, top to bottom:

1. **Scan nodes:** is each big table filtered (`Filter:` on the scan) and are the estimated
   `rows=` plausible for the filter? An estimate equal to the whole table on a selective
   filter means the predicate can't prune, or stats are missing.
2. **Join labels:** any `DS_BCAST_INNER` on a large table, `DS_DIST_BOTH`, or
   `DS_DIST_ALL_INNER`? Can you join on the distkey or shrink that side first?
3. **Join types:** `Hash Join` is normal, `Merge Join` is best, `Nested Loop` is correct only
   for intended non-equi/cross joins — otherwise a join predicate is missing.
4. **Row growth:** does any join's `rows=` exceed its larger input? That's fan-out (§4).
5. **Warnings:** a `----- Tables missing statistics -----` section means estimates are guesses;
   run `ANALYZE` on those tables if you own them, or expect a conservative plan.
6. **Width:** large `width=` on wide `varchar(65535)` columns you don't need → prune them.

`EXPLAIN` gives estimates only. After running, compare to actuals in `SYS_QUERY_DETAIL`
(`performance-diagnosis.md`).

## 9. Review checklist (someone else's SQL)

- [ ] Correct dialect (no Postgres-only syntax — `dialect.md`)
- [ ] No `SELECT *` on wide tables; columns pruned in CTEs
- [ ] Time filters are half-open ranges on raw columns
- [ ] No functions/casts on join keys or sort-key filters
- [ ] Every join in an aggregate is one-row-per-key on the joined side
- [ ] `NOT EXISTS` instead of `NOT IN`; `UNION ALL` unless dedup is required
- [ ] Money/ratio math is decimal, not integer division or integer `AVG`
- [ ] Deterministic tiebreakers in `ROW_NUMBER()`
- [ ] EXPLAIN shows no large broadcasts, `DS_DIST_BOTH`, or accidental nested loops
- [ ] Grain verified with counts (rows in = rows out where expected)
