# Finding objects, system views and privileges

## SHOW first

```sql
SHOW DATABASES;
SHOW SCHEMAS FROM DATABASE analytics;
SHOW TABLES FROM SCHEMA analytics.public LIKE '%order%';
SHOW COLUMNS FROM TABLE analytics.public.orders;
SHOW TABLE public.orders;        -- full CREATE TABLE incl. DISTKEY/SORTKEY/ENCODE
SHOW VIEW rpt.mv_daily_orders;   -- view / MV / late-binding view definition
```

List commands return at most 10,000 rows — filter with `LIKE`. `SHOW TABLES` only lists
tables you can access (owner, superuser, or USAGE on schema + SELECT).

For bulk/structured metadata use the `SVV_ALL_*` / `SVV_REDSHIFT_*` views
(`svv_all_tables`, `svv_all_columns`, `svv_redshift_columns`) — they cover local, datashare
and external objects. `information_schema.columns` works for local tables but misses
external/datashare objects; `pg_catalog` is incomplete — avoid for stats.

```sql
SELECT schema_name, table_name, column_name, data_type, character_maximum_length
FROM svv_all_columns
WHERE database_name = 'analytics' AND schema_name = 'public' AND table_name = 'orders'
ORDER BY ordinal_position;
```

## Which system views exist where

| Family | Provisioned single-AZ | Provisioned Multi-AZ | Serverless |
|---|---|---|---|
| `SYS_*` (monitoring) | yes | yes | yes |
| `SVV_*` (metadata) | yes | yes | most (some provisioned-only, e.g. `SVV_DISKUSAGE`) |
| `STL_*`, `STV_*`, `SVL_*`, `SVCS_*` | yes | no | no |

Translations: `stl_query`/`svl_qlog` → `sys_query_history`; `svl_query_summary` /
`svl_query_report` → `sys_query_detail`; `stl_querytext` → `sys_query_text`;
`stl_load_errors` → `sys_load_error_detail`; `stv_inflight`/`stv_recents` →
`sys_query_history WHERE status = 'running'`; `stv_sessions` → `sys_session_history`;
`stl_explain` → `sys_query_explain`.

Column-name gotchas: `sys_query_history` uses `query_text`, `start_time`, `elapsed_time`
(µs); `svv_table_info` uses `"table"` (quoted), `"schema"`, `tbl_rows`, `size` (MB).

## "relation does not exist"

1. Does it exist, and where? `SELECT database_name, schema_name, table_name FROM
   svv_all_tables WHERE table_name = 'orders';` (exact `=`; `LIKE '_'` is a wildcard).
2. Are you in the right database? Cross-database reads need `db.schema.table`.
3. `SHOW search_path;` — but just qualify names; external and datashare schemas can't be on
   the search path at all.
4. Case: on case-sensitive warehouses (zero-ETL), `"Orders"` ≠ `orders`.
5. On Serverless/Multi-AZ, `stl_*`/`stv_*` "don't exist" — use `SYS_*`.
6. Permission can look like absence in `SHOW`/`svv_all_tables` (rows you can't see).

## Privileges

```sql
SELECT HAS_TABLE_PRIVILEGE('public.orders', 'SELECT');                    -- current user
SELECT * FROM svv_relation_privileges WHERE identity_name = '<user_or_role>';
SELECT * FROM svv_user_grants WHERE user_name = '<user>';                  -- roles granted
SELECT * FROM svv_role_grants;                                             -- role -> role
SELECT * FROM svv_database_privileges WHERE identity_name = '<user_or_role>';
```

- SELECT on a table needs **USAGE on its schema** too; cross-database/datashare/zero-ETL
  databases may need database-level `USAGE`.
- IAM-mapped identities look like `"IAMR:RoleName"` / `"IAM:user"`; Identity Center
  identities like `"AWSIDC:group"`. They contain a colon — always double-quote them.
- `GRANT SELECT ON ALL TABLES IN SCHEMA s TO ...` covers existing tables only; future tables
  need `ALTER DEFAULT PRIVILEGES` (inspect with `svv_default_privileges`).
- Monitoring: grant the `sys:monitor` role to see other users' queries in `SYS_*` and to read
  `svv_table_info`.
- `permission denied` on a datashare write is a missing grant from the producer, not an
  unsupported operation.
