# Table, view and materialized-view design

Physical design decides how much any query against a table can skip and how much data its
joins move. Get it right once and every query benefits.

## Contents
1. Decision procedure for a new table
2. Distribution
3. Sort keys
4. Column types and widths
5. Compression (ENCODE)
6. Constraints, IDENTITY, defaults
7. Changing a table: ALTER, CTAS, deep copy
8. Views and late-binding views
9. Materialized views
10. Worked example

## 1. Decision procedure for a new table

1. **Who reads it, how?** List the 2–3 dominant queries: which column they join on, which
   column they range-filter on, how many rows they return.
2. **Size class.** Under ~a few million rows and rarely updated → candidate for `ALL`. Large
   fact/event table → `KEY` on its dominant join column, or `AUTO`.
3. **Pick the distkey** = the column used to join this table to the *other large* table it is
   most often joined with, and give that table the same distkey. High cardinality, evenly
   spread, rarely NULL. (§2)
4. **Pick the sort key** = the column most queries range-filter on (usually an event
   timestamp), first. Add a second column only if queries filter on both. (§3)
5. **Types:** smallest correct type; VARCHAR sized to real data with headroom. (§4)
6. **Leave `ENCODE` to AUTO** unless you have a measured reason. (§5)
7. **Unsure?** `DISTSTYLE AUTO` + `SORTKEY AUTO` and revisit with
   `SVV_ALTER_TABLE_RECOMMENDATIONS` after the workload has run for a while.

## 2. Distribution

| Style | Use for | Watch out |
|---|---|---|
| `AUTO` (default) | Most tables when access patterns are unknown | May change over time (recorded in `SYS_AUTO_TABLE_OPTIMIZATION`) |
| `KEY (col)` | Large tables joined on `col`, especially to another large table distributed on the same column | Low-cardinality or skewed `col` (e.g. `status`, a dominant `pharmacy_id`) piles rows on one slice; NULLs all land together |
| `ALL` | Small, slowly changing dimensions joined from many places | Storage × nodes; every write touches every node |
| `EVEN` | Large tables with no dominant join, or a skewed would-be key | Every join to it redistributes something |

One table, one distkey. When a fact joins to two big tables on different keys, distribute on
the larger/more frequent join and accept redistribution for the other (or keep a second,
differently distributed copy if the query is critical).

Check skew after loading: `SELECT "table", skew_rows FROM svv_table_info` — near 1.0 is
even; above ~4 deserves a different key.

## 3. Sort keys

- Zone maps skip 1 MB blocks whose min/max can't match a predicate. Sorting makes those
  ranges tight. The **first** sort-key column does most of the work.
- `COMPOUND SORTKEY (a, b)` — helps filters on `a`, and on `(a, b)`; little for `b` alone.
  Right for time-series (`event_ts` first).
- `INTERLEAVED SORTKEY` — equal weight to each column; expensive to maintain (`VACUUM
  REINDEX`), poor for steadily increasing columns like timestamps. Rarely the right answer
  today; prefer compound or AUTO.
- A sort key on the join column of both tables (plus matching distkey) enables a **merge
  join**, the cheapest join — when both are mostly sorted.
- Leave the first sort-key column uncompressed (`ENCODE RAW`) — ENCODE AUTO does this; if you
  set encodings by hand, don't compress it.
- Appended rows land unsorted; automatic vacuum sorts them over time. A heavily unsorted
  table loses its zone-map benefit (`SVV_TABLE_INFO.unsorted`, `vacuum_sort_benefit`).

## 4. Column types and widths

- Rows are stored at actual length, so a wide VARCHAR costs nothing on disk — but **query
  memory** is planned from widths. With statistics the planner uses real averages; without,
  it falls back to declared width, oversizing hash/sort grants and causing spills or
  misestimates. Very wide columns (`VARCHAR(65535)`) are also skipped by `ANALYZE`, so they
  never get those statistics. Size VARCHARs to the data plus headroom, especially join and
  group-by columns.
- Use `DATE` when time of day is irrelevant, `SMALLINT`/`INTEGER` where ranges allow,
  `BOOLEAN` not `'Y'/'N'`, `BIGINT` cents or `DECIMAL(18,2)` for money.
- Join columns must have **identical types** on both sides; implicit casts on join keys
  defeat co-location and statistics.
- `NOT NULL` where true — it is enforced and helps the planner.

## 5. Compression (ENCODE)

`ENCODE AUTO` is the default and the right choice almost always. If tuning by hand:
`AZ64` for numeric/date/timestamp, `ZSTD` for VARCHAR, `BYTEDICT` for low-cardinality
strings, `RAW` for the first sort-key column. `ANALYZE COMPRESSION table;` suggests encodings
for an existing table (takes a lock and samples; not for busy production tables).

## 6. Constraints, IDENTITY, defaults

- `PRIMARY KEY`, `UNIQUE`, `FOREIGN KEY`: accepted, **not enforced**, used by the planner as
  truths. Declare them only when your load process guarantees them; a false declaration can
  produce wrong results.
- `BIGINT IDENTITY(1,1)` for surrogate keys. Values are unique but not consecutive or in
  insert order, and parallel loads interleave them.
- `DEFAULT GETDATE()` / `SYSDATE` for load timestamps.

## 7. Changing a table

- Supported in place: `ALTER TABLE t ALTER DISTSTYLE KEY DISTKEY c;`,
  `ALTER TABLE t ALTER DISTSTYLE ALL|EVEN|AUTO;`, `ALTER TABLE t ALTER SORTKEY (c1, c2);`
  / `ALTER SORTKEY AUTO`, `ALTER TABLE t ALTER COLUMN c ENCODE zstd;`, widening a VARCHAR
  (`ALTER COLUMN c TYPE VARCHAR(500)`), one `ADD COLUMN` per statement. These rewrite data in
  the background; on large tables they take time and resources — confirm before running.
- Anything else (type change, column order): **CTAS + swap**:

```sql
BEGIN;
CREATE TABLE analytics.orders_new
  DISTKEY (patient_id) COMPOUND SORTKEY (created_at)
AS SELECT * FROM analytics.orders;
ALTER TABLE analytics.orders RENAME TO orders_old;
ALTER TABLE analytics.orders_new RENAME TO orders;
COMMIT;
-- verify counts, then DROP TABLE analytics.orders_old;  (confirm first)
```

CTAS does not copy constraints, defaults, IDENTITY or grants — re-apply them. Views that
reference the table by name break on rename unless they are late-binding (§8).

## 8. Views and late-binding views

- A normal view is schema-bound: dropping/recreating a referenced table fails or breaks it.
- `CREATE VIEW v AS SELECT ... WITH NO SCHEMA BINDING;` — **late-binding**: resolves at query
  time, survives base-table rebuilds, required for views over external (Spectrum) tables and
  convenient over tables you don't control (replicas, other teams' schemas). Columns must
  be schema-qualified inside it.
- Views add no speed: the planner inlines them. A function applied inside a view (e.g.
  `LOWER(email) AS email`) becomes a function on every join/filter through it — keep view
  columns raw where they will be joined or filtered.
- `SHOW VIEW schema.view;` prints the definition of a view, late-binding view or MV.

## 9. Materialized views

Use an MV when the same expensive join/aggregate is read often (dashboards, APIs) and can
be a few minutes stale.

```sql
CREATE MATERIALIZED VIEW analytics.mv_daily_orders
  DISTSTYLE KEY DISTKEY (pharmacy_id)
  SORTKEY (order_day)
  AUTO REFRESH YES
AS
SELECT pharmacy_id,
       DATE_TRUNC('day', created_at) AS order_day,
       COUNT(*)            AS orders,
       SUM(total_in_cents) AS total_cents
FROM public.orders
GROUP BY 1, 2;
```

- `AUTO REFRESH` defaults to **NO** — without it the MV silently serves the last refresh.
  Staleness: `SELECT * FROM svv_mv_info WHERE name = 'mv_daily_orders';` (`is_stale`);
  history: `SYS_MV_REFRESH_HISTORY`.
- Manual: `REFRESH MATERIALIZED VIEW analytics.mv_daily_orders;` (no `CONCURRENTLY`).
- Redshift picks incremental or full refresh based on the definition. Simple
  `SELECT/WHERE/GROUP BY` with `SUM`/`COUNT` and inner joins refresh incrementally; some
  constructs (and history-mode zero-ETL tables) force full recompute. Check the refresh
  type in `SYS_MV_REFRESH_HISTORY` after the first refresh.
- `AUTO REFRESH YES` is rejected when the MV reads external (Spectrum/federated) tables, uses
  mutable functions, or is built on another MV — schedule a refresh instead.
- No `ORDER BY` in the definition; give the MV its own `DISTKEY`/`SORTKEY` for how it will be
  queried (default distribution is EVEN).
- Pre-aggregate to the grain the dashboard needs, and store raw columns (e.g. the day as a
  `DATE`/timestamp, not a formatted string) so filters on the MV can prune.
- Automatic query rewrite can make queries against base tables use a matching MV; don't
  count on it — query the MV directly.

## 10. Worked example

Need: daily revenue and order counts per pharmacy, filtered by date range, joined to
pharmacy names. Base: `orders` (100M rows, event time `created_at`), `pharmacies` (5K rows).

- `orders`: `DISTKEY (patient_id)` if it's also joined to patient-level tables a lot,
  otherwise `AUTO`; `SORTKEY (created_at)`.
- `pharmacies`: `DISTSTYLE ALL` (tiny, joined everywhere) or `AUTO` (will choose ALL).
- Dashboard layer: the MV above, `SORTKEY (order_day)`, joined to `pharmacies` at query
  time (broadcast of 5K rows is free).
- Query: `WHERE order_day >= '2026-10-01' AND order_day < '2026-11-01'` on the MV.
