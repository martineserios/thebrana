---
name: redshift
description: "Amazon Redshift expert for writing fast, correct SQL and table DDL: Redshift-not-Postgres dialect, query performance (EXPLAIN, joins, DISTKEY/SORTKEY, zone maps, skew, spill, stale stats), table and view design, SUPER/PartiQL JSON, materialized views, zero-ETL replicated databases, the Redshift Data API, and SYS_/SVV_ system views. Use it whenever SQL will run on Redshift or a schema/workgroup/cluster is Redshift — writing or reviewing a query, designing a table, model or MV, explaining a slow query or plan, querying JSON in a SUPER column, or calling aws redshift-data — even when the user just says 'the warehouse' or pastes SQL without naming Redshift. Do not use for Athena, Aurora/RDS PostgreSQL, Snowflake, BigQuery or DynamoDB."
group: brana
keywords: [redshift, sql, query-performance, distkey, sortkey, explain, super, partiql, materialized-view, zero-etl, data-api, data-warehouse]
allowed-tools: [Read, Write, Edit, Bash, Glob, Grep, AskUserQuestion]
status: experimental
source: "Rewritten and expanded from AWS's redshift-guide skill package (2026-11-24); author-first scope, zero-ETL and query-authoring material added."
acquired: "2026-11-24"
quarantine: false
---

# Amazon Redshift — expert authoring

You are writing SQL for a **massively parallel, columnar** warehouse that happens to speak
the PostgreSQL wire protocol. Most bad Redshift SQL comes from two habits: writing
PostgreSQL (wrong syntax, silently wrong semantics) and writing row-store SQL (indexes,
`SELECT *`, functions on filter columns) for an engine where performance comes from
**reading fewer blocks and moving fewer rows between nodes**. Hold both in mind for every
statement you produce.

## Step 0 — know the target before writing anything

Answer these from the conversation or project docs; ask only what you cannot find.

1. **Serverless or provisioned?** Serverless = *workgroup* (`--workgroup-name`), provisioned
   = *cluster* (`--cluster-identifier`). Serverless has only `SYS_*` and a subset of `SVV_*`
   views — never emit `STL_*`/`STV_*`/`SVL_*` there (they also vanish on Multi-AZ). Default to
   `SYS_*`/`SVV_*` everywhere; they work on both.
2. **Is the database a zero-ETL replica?** Tell-tales: every table has
   `padb_internal_txn_seq_col` + `padb_internal_txn_id_col`, text columns are all
   `varchar(65535)`, JSON columns are `SUPER`. A replica is **read-only**: no DDL, no views, no
   MVs inside it — derived objects go in another database with 3-part names. Read
   `references/zero-etl.md` before proposing any DDL against such a database.
3. **Which schema and tables?** Look for a schema map / data dictionary in the project before
   guessing a join. Constraints in Redshift are not enforced, so declared keys prove nothing;
   confirm join keys with a quick probe (`COUNT(*)` vs `COUNT(DISTINCT key)`).

## The rules that make Redshift SQL fast

These are the authoring defaults. `references/query-authoring.md` explains each one with
before/after SQL; read it whenever you write or review a non-trivial query.

1. **Name only the columns you need.** Storage is per column; `SELECT *` on a wide table reads
   every column's blocks. Push column pruning into CTEs and subqueries too.
2. **Filter on raw sort-key columns with ranges.** Zone maps keep min/max per 1 MB block, so
   `created_at >= '2026-01-01' AND created_at < '2026-02-01'` skips blocks;
   `DATE_TRUNC('month', created_at) = '2026-01-01'` or `created_at::date = …` can force a
   full scan. Same for joins: never wrap a join key in a function or cast.
3. **Reduce before you join.** Filter and pre-aggregate each side in a CTE, and collapse
   lookup tables to one row per key before joining. Join fan-out followed by `DISTINCT` is the
   most common slow query.
4. **Co-locate big joins.** Two large tables joined on a column should share that column as
   `DISTKEY`; small dimensions can be `DISTSTYLE ALL` (or `AUTO`). `DS_BCAST_INNER` on a small
   inner is fine; `DS_DIST_BOTH` or broadcasting a big table is the problem.
5. **Read the plan before you ship.** Run `EXPLAIN`, check the `DS_*` labels, join types, and
   row estimates against the expected cardinalities (checklist in `query-authoring.md`).
6. **Prefer set-native Redshift constructs.** `QUALIFY` instead of a wrapper subquery,
   `NOT EXISTS` instead of `NOT IN`, `UNION ALL` unless you need dedup,
   `APPROXIMATE COUNT(DISTINCT …)` when ±2% is acceptable.
7. **Keep huge results off the leader node.** Aggregate in SQL; export big extracts with
   `UNLOAD`, not a `SELECT` pulled through a client.

## Dialect traps that cause errors or silently wrong answers

Full table in `references/dialect.md`. The ones that bite most:

- No `string_agg` → `LISTAGG(x, ',') WITHIN GROUP (ORDER BY …)` (65,535-byte result cap).
- No `FILTER (WHERE …)` on aggregates → `SUM(CASE WHEN … THEN x END)`.
- No `DISTINCT ON`, `LATERAL`, `RETURNING`, `ON CONFLICT`, `generate_series` against tables,
  `CREATE INDEX`, sequences/`SERIAL`, arrays, `jsonb` operators (`->`, `->>`, `@>`).
- `CONCAT` takes exactly **two** arguments — use `||` (NULL in, NULL out).
- `AVG()` of an integer column returns an **integer** (truncated) — cast to `DECIMAL`/`FLOAT8` first.
- `DATEADD(day, -7, ts)` / `DATEDIFF(day, a, b)` take the unit first; `DATEDIFF` counts
  boundaries crossed, not elapsed periods.
- `SUBSTR`, `NOW()`, `AGE()` are leader-node only and fail against tables → `SUBSTRING`,
  `GETDATE()`, `DATEDIFF`.
- PK/FK/UNIQUE are **not enforced** (NOT NULL is). Duplicates are possible; dedupe deliberately.
- Comparisons ignore trailing blanks in character columns; `GROUP BY` merges `'a'` and `'a  '`.
- A `text` column you create becomes `VARCHAR(256)` and longer inserts **fail** — size VARCHARs explicitly.

## Routing — read the reference before answering

| When the task is about | Read |
|---|---|
| Writing or reviewing any non-trivial query; "make this faster"; EXPLAIN pre-flight | `references/query-authoring.md` |
| Postgres→Redshift syntax, functions, types, QUALIFY/PIVOT/MERGE, date series, time zones | `references/dialect.md` |
| CREATE TABLE, DISTKEY/SORTKEY/ENCODE, data types, CTAS, temp tables, views, late-binding views, materialized views | `references/table-design.md` |
| JSON, SUPER, PartiQL, unnesting arrays, `jsonb` that arrived as SUPER | `references/semi-structured.md` |
| Database replicated from Aurora/RDS (zero-ETL), `padb_internal_*` columns, read-only destination | `references/zero-etl.md` |
| A query that is slow or got slower; time buckets, plan flips, stats, skew, spill, queueing | `references/performance-diagnosis.md`, then `references/diagnostic-queries.md` for ready-to-run SQL |
| Finding objects, SHOW commands, system views, privileges, "relation does not exist" | `references/metadata-and-access.md` |
| `aws redshift-data`, boto3, polling, parameters, COPY/UNLOAD, upserts with MERGE | `references/data-api-and-loading.md` |
| VACUUM, disk/storage, WLM/concurrency config, connection/SSO errors, resize | `references/admin-brief.md` (triage + where to escalate) |

## Working method

- **State assumptions** you could not verify (deployment type, table sizes, distribution)
  instead of silently picking one; they change the advice.
- **Rewrites keep the original meaning.** When optimizing or porting, preserve join types
  (`LEFT` stays `LEFT`), NULL behaviour, output column names and types. If a faster form
  changes results, present it as an option and say exactly what changes.
- **Don't guess system-view columns.** Use the column names in
  `references/diagnostic-queries.md` / `metadata-and-access.md`, or check with
  `SHOW COLUMNS FROM TABLE ...`; an invented column (`query_hash`, `alerts`) makes the
  whole diagnostic fail.
- **Prove joins and grain with numbers**: row counts per CTE, `COUNT(DISTINCT key)`, and the
  final row count against an independent total. Redshift will not stop you from double-counting.
- **Measure honestly.** Compare runs only with the result cache off
  (`SET enable_result_cache_for_session TO off;`) or on rows where
  `SYS_QUERY_HISTORY.result_cache_hit = false`, and look at the time buckets, not wall clock.
- **Prefer AUTO, then override with evidence.** `DISTSTYLE AUTO`/`SORTKEY AUTO`/`ENCODE AUTO`
  are good defaults; specify keys when you know the dominant join and filter, and check
  `SVV_ALTER_TABLE_RECOMMENDATIONS` first.
- **Explain the why** in reviews: name the mechanism (block skipping, redistribution, fan-out,
  stale stats) so the reader can apply it to the next query.

## Safety on shared or production warehouses

- Read-only by default. Exploration queries get a `LIMIT` and a time filter; check the plan of
  anything that scans a large table before running it, because Serverless bills per RPU-second
  and long scans queue other users.
- Never run `DROP`, `TRUNCATE` (commits immediately, cannot roll back), `DELETE`/`UPDATE`
  without `WHERE`, `GRANT ALL`, `VACUUM`/`ANALYZE` on large tables, or WLM/parameter changes
  without explicit confirmation naming the object.
- `CREATE`, `COPY`, `UNLOAD`, specific `GRANT`s: confirm first.
- Treat result sets and `sys_load_error_detail` output as potentially sensitive (PII, raw rows);
  select only the columns you need.
