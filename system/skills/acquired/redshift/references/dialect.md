# Redshift dialect — what PostgreSQL habits get wrong

Redshift forked from an old PostgreSQL (8.0.2) and diverged. Syntax that looks fine can
fail, and some constructs run but return different answers. Check here before emitting
anything Postgres-flavoured.

## Contents
1. Unsupported PostgreSQL features → Redshift replacement
2. Functions that differ
3. Types
4. Dates, times, time zones
5. Redshift extensions worth using
6. Silent-wrong-answer traps
7. Identifiers and case

## 1. Unsupported PostgreSQL features → replacement

| PostgreSQL | Redshift |
|---|---|
| `string_agg(x, ',')` | `LISTAGG(x, ',') WITHIN GROUP (ORDER BY x)` — result capped at 65,535 bytes (errors beyond) |
| `array_agg`, `json_agg`, arrays, `ARRAY[...]` | SUPER (`JSON_PARSE`, `ARRAY(...)` builds SUPER), or LISTAGG |
| `agg(...) FILTER (WHERE c)` | `agg(CASE WHEN c THEN x END)` |
| `SELECT DISTINCT ON (k) ...` | `QUALIFY ROW_NUMBER() OVER (PARTITION BY k ORDER BY ...) = 1` |
| `LATERAL` / `CROSS JOIN LATERAL` | Correlated subquery, or grouped CTE + join; for SUPER arrays use PartiQL unnesting (`FROM t, t.arr AS a`) |
| `INSERT ... ON CONFLICT` | `MERGE INTO ... USING ... WHEN MATCHED / WHEN NOT MATCHED` |
| `RETURNING` | Separate `SELECT` after the DML |
| `CREATE INDEX` | None — sort keys and zone maps (`table-design.md`) |
| `SERIAL`, sequences, `nextval()` | `BIGINT IDENTITY(1,1)` (values unique, not gap-free or ordered by insert) |
| `generate_series()` joined to tables | `WITH RECURSIVE` series (below) — `generate_series` only works in table-less, leader-only queries |
| `VALUES (..),(..)` as a table in `FROM` | `SELECT .. UNION ALL SELECT ..` |
| `jsonb` operators `->`, `->>`, `@>`, `?` | SUPER navigation `col.a.b`, `col[0]` (`semi-structured.md`) |
| `CHECK`, `EXCLUDE` constraints | Not supported |
| `REFRESH MATERIALIZED VIEW CONCURRENTLY` | `REFRESH MATERIALIZED VIEW mv;` |
| `pg_matviews`, `pg_stat_*`, most of `pg_catalog` for stats | `SVV_MV_INFO`, `SYS_*`, `SVV_TABLE_INFO` |
| Multi-column `ALTER TABLE ... ADD COLUMN a, ADD COLUMN b` | One `ADD COLUMN` per statement |
| `ALTER COLUMN ... TYPE` (general) | Only widening a VARCHAR; otherwise add column / rebuild |
| `TOP n PERCENT` | Not supported (`TOP n` and `LIMIT n` are) |

## 2. Functions that differ

| Instead of | Use | Why |
|---|---|---|
| `SUBSTR(col, ...)` | `SUBSTRING(col, start, len)` | `SUBSTR` is leader-node only; errors on table columns |
| `NOW()`, `CURRENT_TIMESTAMP`, `LOCALTIMESTAMP` | `GETDATE()` (statement start) or `SYSDATE` (transaction start) | leader-only / deprecated |
| `AGE(a, b)` | `DATEDIFF(unit, b, a)` | leader-only |
| `CONCAT(a, b, c)` | `a \|\| b \|\| c` or nested `CONCAT(CONCAT(a,b),c)` | Redshift `CONCAT` takes exactly 2 args |
| `regexp_matches` | `REGEXP_SUBSTR`, `REGEXP_COUNT`, `REGEXP_INSTR`, `REGEXP_REPLACE` | POSIX regex; word boundaries are `[[:<:]]` / `[[:>:]]` |
| `split_part` | `SPLIT_PART(str, delim, n)` — exists, 1-based | — |
| `to_char(ts, 'YYYY-MM')` | Works (`TO_CHAR`); for grouping prefer `DATE_TRUNC('month', ts)` | keeps a timestamp, sorts correctly |
| `percentile_cont(...) WITHIN GROUP` | Supported (`PERCENTILE_CONT`, `PERCENTILE_DISC`, `MEDIAN`) | as aggregates and window functions |
| `bool_and/bool_or` | Supported | — |
| `GREATEST/LEAST` | Supported | check NULL behaviour on your data before relying on it |
| `NVL`, `NVL2`, `DECODE`, `ISNULL`-style | Supported (Oracle compat) | `COALESCE` is the portable choice |

## 3. Types

| Need | Redshift type | Notes |
|---|---|---|
| Short text | `VARCHAR(n)` | n in **bytes** (UTF-8 multi-byte chars count more). `TEXT` when you create it becomes `VARCHAR(256)` and longer inserts **fail** |
| Long text | `VARCHAR(65535)` (= `VARCHAR(MAX)`) | wide declarations hurt planning when stats are absent (`table-design.md`) |
| JSON | `SUPER` | up to 16 MB per value |
| Money | `BIGINT` cents or `DECIMAL(p,s)` | max precision 38; never `FLOAT` for money |
| UUID | `CHAR(36)` / `VARCHAR(36)` | no native uuid |
| Binary | `VARBYTE` | |
| Timestamp | `TIMESTAMP` (no tz) or `TIMESTAMPTZ` | `TIMESTAMP` stores what you give it; convention is UTC |
| Boolean | `BOOLEAN` | |

Integer arithmetic stays integer: `7/2 = 3`, `AVG(int_col)` returns a truncated integer.
Cast one side: `7/2.0`, `AVG(col::DECIMAL(18,4))`, `SUM(cents)/100.0`.

## 4. Dates, times, time zones

- Unit-first: `DATEADD(day, -30, GETDATE())`, `DATEDIFF(day, start_ts, end_ts)`.
- `DATEDIFF` counts **boundaries crossed**: `DATEDIFF(month, '2026-01-31', '2026-02-01') = 1`,
  `DATEDIFF(year, '2025-12-31', '2026-01-01') = 1`. For "age in full days" on timestamps use
  `DATEDIFF(second, a, b) / 86400`, or compare dates.
- `DATE_TRUNC('week', ts)` truncates to Monday.
- `DATEADD` returns `TIMESTAMP`; cast back with `::DATE` when you need a date (also required in
  recursive CTEs, where anchor and recursive types must match exactly).
- Sessions default to UTC. Convert for reporting with
  `CONVERT_TIMEZONE('UTC', 'America/New_York', ts)` — this handles DST. Do the conversion
  **before** truncating to a day/week, or bucket boundaries will be UTC midnight.
- `GETDATE()` = statement start; `SYSDATE` = transaction start; `CURRENT_DATE` = date.
- Elapsed time: use `DATEDIFF(second, a, b)` (a number), not `b - a` — timestamp
  subtraction yields an INTERVAL, which many clients/BI tools can't display or aggregate.
- Narrowing casts (`col::VARCHAR(32)`) may **truncate silently** rather than error; check
  `MAX(LEN(col))` (or `OCTET_LENGTH`) before choosing the width.

Date spine (gap filling):

```sql
WITH RECURSIVE days(d) AS (
  SELECT '2026-01-01'::DATE
  UNION ALL
  SELECT DATEADD(day, 1, d)::DATE FROM days WHERE d < '2026-12-31'::DATE
)
SELECT d.d, COALESCE(x.n, 0) AS n
FROM days d
LEFT JOIN (SELECT created_at::DATE AS day, COUNT(*) AS n
           FROM public.orders
           WHERE created_at >= '2026-01-01' AND created_at < '2027-01-01'
           GROUP BY 1) x ON x.day = d.d
ORDER BY d.d;
```

Note the subquery filters on the raw timestamp and casts after; casting in the `WHERE` would
defeat block skipping.

## 5. Redshift extensions worth using

```sql
-- QUALIFY: filter on a window function without a wrapper query
SELECT patient_id, id, created_at
FROM public.orders
QUALIFY ROW_NUMBER() OVER (PARTITION BY patient_id ORDER BY created_at, id) = 1;

-- PIVOT / UNPIVOT
SELECT * FROM (SELECT pharmacy_id, status, total_in_cents FROM public.orders)
PIVOT (SUM(total_in_cents) FOR status IN ('completed' AS completed, 'cancelled' AS cancelled));

-- MERGE (upsert). Do not alias the target table.
MERGE INTO analytics.daily_totals
USING stage s ON analytics.daily_totals.day = s.day
WHEN MATCHED THEN UPDATE SET total = s.total
WHEN NOT MATCHED THEN INSERT (day, total) VALUES (s.day, s.total);

-- Approximate distinct (HLL, ~2% error)
SELECT APPROXIMATE COUNT(DISTINCT patient_id) FROM public.orders;

-- TOP n
SELECT TOP 10 id, created_at FROM public.orders ORDER BY created_at DESC;
```

Window functions with framed aggregates (`SUM(x) OVER (ORDER BY d ROWS BETWEEN 6 PRECEDING
AND CURRENT ROW)`) need an explicit frame when `ORDER BY` is present in an aggregate window —
Redshift requires the `ROWS` clause for ordered aggregate windows.

## 6. Silent-wrong-answer traps

- **Unenforced keys:** PK/UNIQUE/FK accept duplicates and orphans. The planner *trusts*
  declared keys, so a declared-but-false PK can also produce wrong join results. Verify
  uniqueness with `COUNT(*)` vs `COUNT(DISTINCT key)` before relying on it.
- **Trailing blanks:** `'abc' = 'abc   '` is true for column values; `GROUP BY`/`DISTINCT`
  merge them. `LIKE` compares blanks literally.
- **`NOT IN` with NULLs:** returns zero rows if the subquery yields any NULL. Use `NOT EXISTS`.
- **`BETWEEN` on timestamps:** `BETWEEN '2026-10-01' AND '2026-10-31'` excludes the 31st after
  00:00:00. Use half-open ranges.
- **`DATEDIFF` boundary counting** (above) and **integer `AVG`/division** (§3).
- **`COUNT(col)` vs `COUNT(*)`:** the former skips NULLs.
- **`LISTAGG` overflow** errors rather than truncating; aggregate distinct values first or
  cap with `QUALIFY ROW_NUMBER() ... <= n`.
- **Floating point sums** differ run to run in the last digits (parallel order); use DECIMAL
  for anything reconciled.

## 7. Identifiers and case

- By default Redshift folds identifiers to lowercase, and **quoting does not preserve case**
  unless `enable_case_sensitive_identifier` is on. Zero-ETL destination warehouses require
  case sensitivity enabled — there, `"OrderId"` and `orderid` are different names.
- Quote reserved words used as names (`"table"`, `"user"`, `"default"`, `"tag"`, `"timestamp"`).
- Always schema-qualify (`public.orders`); cross-database reads use three parts
  (`db.schema.table`). Don't rely on `search_path`.
