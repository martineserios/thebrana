# Zero-ETL replicated databases (Aurora / RDS → Redshift)

A zero-ETL integration continuously replicates an operational database (Aurora
PostgreSQL/MySQL, RDS, DynamoDB, some SaaS sources) into a Redshift **destination
database**. Querying it is ordinary Redshift SQL; designing around it is not.

Sources: AWS docs — [Considerations](https://docs.aws.amazon.com/redshift/latest/mgmt/zero-etl.reqs-lims.html),
[Creating destination databases](https://docs.aws.amazon.com/redshift/latest/mgmt/zero-etl-using.creating-db.html),
[Querying and creating MVs](https://docs.aws.amazon.com/redshift/latest/mgmt/zero-etl-using.querying-and-creating-materialized-views.html),
[Aurora PostgreSQL type mapping](https://docs.aws.amazon.com/AmazonRDS/latest/AuroraUserGuide/zero-etl.querying.html).

## How to recognise one

- Every table carries two appended columns, `padb_internal_txn_seq_col` and
  `padb_internal_txn_id_col` (replication bookkeeping; not documented by AWS — don't build
  logic on them without testing).
- Postgres `text` / `varchar` arrive as `VARCHAR(65535)`; `jsonb`/`json`/arrays as `SUPER`;
  `uuid` as `VARCHAR(36)`; `timestamptz` as `TIMESTAMPTZ`.
- `SELECT * FROM svv_integration;` lists integrations; `svv_integration_table_state` shows
  per-table state (`Synced`, `ResyncRequired`, ...).

## Rules

- **The destination database is read-only.** You can't create tables, views or
  materialized views in it, and can't write to the replicated tables. Schema changes happen
  in the source and replicate. (Temp tables in your session still work.)
- **Derived objects live in another database** on the same warehouse, reading the replica
  with **three-part names** (`replica_db.public.orders`) or through an external schema
  mapped to it. Plan for an `analytics` (writable) database next to the replica.
- **MVs over replicated tables are supported** from that other database, including
  `AUTO REFRESH YES` (AWS's own example uses it). Tables in *history mode* produce MVs that
  always fully recompute. Have a fallback ready: if `CREATE` rejects `AUTO REFRESH YES`
  (e.g. the definition uses a mutable function, or reads another MV), create it without
  and schedule `REFRESH MATERIALIZED VIEW` (Redshift scheduled query / EventBridge). Either
  way, watch freshness with `svv_mv_info.is_stale` and `sys_mv_refresh_history`, since
  auto refresh is best-effort and can lag under load.
- **Only `Synced` tables are queryable** by default; a table in resync or failed state
  errors or disappears until `QUERY_ALL_STATES` is set on the destination database.
- The target warehouse runs with **case-sensitive identifiers** enabled: a source column
  created as `"createdAt"` must be quoted exactly. Lowercase Rails/Django-style schemas are
  unaffected.
- Source tables need a primary key to replicate; custom types (e.g. Postgres `ENUM`) are
  not supported and put the table in `Failed` state.
- Distribution/sort/encoding of replicated tables is managed by Redshift (not documented as
  user-alterable); treat their physical design as given and check it with
  `SHOW TABLE replica_db.public.orders;` before assuming co-location.

## Design consequences

1. **You can't right-size the replica**, so every text column is `VARCHAR(65535)`:
   `ANALYZE` skips such wide columns and the planner sizes memory from the declared width.
   Joins and `GROUP BY` on these columns are the expensive ones. Mitigations:
   - project only needed columns; never `SELECT *` from replica tables;
   - for hot paths, build an MV or CTAS in the analytics database with right-sized types
     (`status::VARCHAR(32)`, `uuid_col::CHAR(36)`) and your own `DISTKEY`/`SORTKEY`;
   - join on integer ids rather than text keys wherever the model allows.
2. **The replica's layout serves replication, not your queries.** For dashboards and
   repeated heavy joins, an analytics-layer MV with `DISTKEY` on the join key and
   `SORTKEY` on the date column will beat querying replica tables directly.
3. **JSON is SUPER**: extract the attributes you filter or join on into typed MV columns
   (`semi-structured.md`); navigating SUPER on every query is slower and unprunable.
4. **Freshness is seconds-to-minutes and per table.** For reconciliations against the source,
   state the replication lag assumption; check table state before trusting a missing row.
5. **Deletes are physical** (unless history mode is on): you can't reconstruct past states
   from the replica. Snapshot what you need (scheduled CTAS/INSERT into the analytics db).

## Template: analytics layer over a replica

```sql
-- In the writable database (e.g. analytics), not the replica
CREATE SCHEMA IF NOT EXISTS rpt;

CREATE MATERIALIZED VIEW rpt.mv_orders_daily
  DISTSTYLE KEY DISTKEY (pharmacy_id)
  SORTKEY (order_day)
  AUTO REFRESH YES
AS
SELECT o.pharmacy_id,
       DATE_TRUNC('day', o.created_at)::DATE  AS order_day,
       o.status::VARCHAR(32)                  AS status,
       COUNT(*)                               AS orders,
       SUM(o.total_in_cents)                  AS total_cents
FROM replica_db.public.orders o
GROUP BY 1, 2, 3;
```

Then point dashboards at `rpt.*`, filter on `order_day` ranges, and join small dimensions at
query time.
