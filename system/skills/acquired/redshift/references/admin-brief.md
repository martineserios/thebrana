# Admin topics — triage and hand-off

This skill is for people who write SQL and design tables. Warehouse operations are usually
someone else's job (platform/infra team). For these topics: diagnose enough to hand off with
evidence, recommend, and don't change configuration yourself.

## Storage and VACUUM

- Automatic vacuum (delete + sort) and automatic analyze run in the background; check
  `SYS_VACUUM_HISTORY` / `SYS_ANALYZE_HISTORY` before recommending a manual run.
- Pick the mode from evidence: ghost rows (`tbl_rows - estimated_visible_rows`) →
  `VACUUM DELETE ONLY`; unsorted rows **with** `vacuum_sort_benefit > 0` → `VACUUM SORT ONLY`
  (high `unsorted` alone isn't a reason). `VACUUM RECLUSTER` for big tables. VACUUM doesn't
  update statistics — `ANALYZE` separately. Both need confirmation on large tables.
- "Disk full" is usually transient query **spill** or **one skewed node/slice**, not data
  growth; on RA3/Serverless, high local usage is often cache. Attribute space per table with
  `SVV_TABLE_INFO.size` before deleting anything.
- Deep copy (CTAS + swap) is a last resort, not a routine fix.

## Concurrency and queueing (WLM)

- Diagnose with `queue_time` in `SYS_QUERY_HISTORY` and the concurrent-queries query
  (`diagnostic-queries.md` §6). Usually the fix is tuning the long-running neighbour.
- Provisioned levers: Automatic WLM (`service_class_id` 100–107 = auto, 6–13 = manual
  queues), concurrency scaling, Short Query Acceleration, queue priorities, query monitoring
  rules. Serverless levers: base/max RPU capacity or the AI-driven price-performance target.
  All are configuration changes — recommend, don't apply.

## Connectivity and authentication

| Symptom | Usual cause |
|---|---|
| Timeout / connection refused on 5439 | Security group / VPC routing / not publicly accessible — network team |
| `permission denied for relation` | Missing `USAGE` on schema or `SELECT` on table (`metadata-and-access.md`) |
| `permission denied for database <x>` | Missing database-level `USAGE` (datashares, zero-ETL, `awsdatacatalog`) |
| SSO/SAML/Identity Center login failures | IdP metadata, region mismatch, missing principal tags or `sts:TagSession` — identity team |
| `GetClusterCredentials` / `redshift-serverless:GetCredentials` AccessDenied | Caller's IAM policy |
| Connection limit reached | Idle sessions from BI tools / pools; check `sys_session_history` |
| AWS CLI "Token has expired" with SSO profiles | Re-run `aws sso login --profile <profile>` |
| SSL/certificate errors | Driver version / `sslmode`; update the JDBC/ODBC driver |

## Escalate to AWS Support when

A regression lines up with a `redshift_version` change across many unrelated queries;
`planning_time` dominates with no explanation; a resize/restore is stuck. Bring query ids,
the time-bucket breakdown and versions.
