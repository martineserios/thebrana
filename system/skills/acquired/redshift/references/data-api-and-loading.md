# Redshift Data API, loading and exporting

## Data API essentials

The Data API runs SQL over HTTPS with IAM auth — no driver, no open port. Every call is
**asynchronous**: `execute-statement` returns an id; you poll for status, then fetch results.

| Target | Flag (CLI) / param (boto3) |
|---|---|
| Serverless | `--workgroup-name` / `WorkgroupName` |
| Provisioned | `--cluster-identifier` / `ClusterIdentifier` (+ `--db-user` for temporary creds, or `--secret-arn`) |
| Always | `--database` / `Database` |

```bash
ID=$(aws redshift-data execute-statement \
  --workgroup-name "$WG" --database "$DB" \
  --sql "SELECT status, COUNT(*) FROM public.orders WHERE created_at >= :since GROUP BY 1" \
  --parameters '[{"name":"since","value":"2026-10-01"}]' \
  --query Id --output text)

# Long-poll instead of sleeping: each call waits up to 30 s for completion
while :; do
  S=$(aws redshift-data describe-statement --id "$ID" --wait-time-seconds 30 \
        --query Status --output text)
  case "$S" in FINISHED|FAILED|ABORTED) break;; esac
done
[ "$S" = FINISHED ] || { aws redshift-data describe-statement --id "$ID" --query Error --output text; exit 1; }
aws redshift-data get-statement-result --id "$ID" --output json > /tmp/result.json
```

- **Bind values with `--parameters` / `Parameters`** (`:name` placeholders). Parameters bind
  values only — table/column names can't be parameters, so allowlist any identifier you
  interpolate.
- `--wait-time-seconds` (1–30) long-polls. Bound the loop with a deadline for long statements.
- `get-statement-result` with a wait can raise `ResourceNotFoundException` meaning "no
  result yet" — retry, don't report failure.
- Results are paginated (`NextToken`) and kept for **24 hours**; anyone who can call the API
  with the id can read them, so don't select PII you don't need.
- Each `execute-statement` is its own session: temp tables and `SET` don't carry over.
  Use `batch-execute-statement` (runs the list in one transaction/session) or a stored
  procedure for multi-step work.
- Throttling returns HTTP 400 (`ThrottlingException`), not 429; back off.
- Cancelling on timeout (`cancel_statement(Id=...)`) races with completion: if the statement
  finished in the meantime the call raises `ValidationException`. Wrap it in
  `try/except` and re-check the status instead of letting the cancel mask the real outcome.
- Select explicit columns, never `SELECT *`: results are capped per statement, paged
  through the API, and stored for 24 h — wide rows cost time and leak data you didn't need.
- `describe-statement` returns `HasResultSet`, `ResultRows`, `Duration` (ns) and the
  Redshift `RedshiftQueryId` — use that id in `SYS_QUERY_HISTORY` for diagnostics.

Python (boto3) shape:

```python
import time, boto3
rsd = boto3.client("redshift-data")

def run(sql, workgroup, database, params=None, timeout_s=300):
    kw = dict(WorkgroupName=workgroup, Database=database, Sql=sql, WaitTimeSeconds=30)
    if params:
        kw["Parameters"] = [{"name": k, "value": str(v)} for k, v in params.items()]
    d = rsd.execute_statement(**kw)
    sid, deadline = d["Id"], time.monotonic() + timeout_s
    while d["Status"] not in ("FINISHED", "FAILED", "ABORTED"):
        if time.monotonic() > deadline:
            raise TimeoutError(sid)
        d = rsd.describe_statement(Id=sid, WaitTimeSeconds=30)
    if d["Status"] != "FINISHED":
        raise RuntimeError(f"{sid}: {d.get('Error')}")
    if not d.get("HasResultSet"):
        return []
    out, tok = [], None
    while True:
        r = rsd.get_statement_result(Id=sid, **({"NextToken": tok} if tok else {}))
        cols = [c["name"] for c in r["ColumnMetadata"]]
        for rec in r["Records"]:
            out.append({c: (None if f.get("isNull") else next(iter(f.values())))
                        for c, f in zip(cols, rec)})
        tok = r.get("NextToken")
        if not tok:
            return out
```

Large extracts: don't page millions of rows through the API — `UNLOAD` to S3.

## COPY (bulk load from S3)

```sql
COPY analytics.stage_orders
FROM 's3://bucket/prefix/'
IAM_ROLE 'arn:aws:iam::123456789012:role/redshift-load'
FORMAT AS PARQUET;

COPY analytics.stage_csv FROM 's3://bucket/file.csv'
IAM_ROLE '<role-arn>'
CSV IGNOREHEADER 1 DATEFORMAT 'auto' TIMEFORMAT 'auto' MAXERROR 0;
```

- COPY is parallel and far faster than `INSERT ... VALUES`; split input into multiple files
  (a multiple of the slice count) of similar size.
- The `IAM_ROLE` is the role attached to the cluster/namespace, not your own credentials.
- Load errors: `SELECT * FROM sys_load_error_detail ORDER BY start_time DESC LIMIT 20;`
  (contains raw rejected lines — sensitive).
- Load into a staging table, validate, then `MERGE` into the target.

## Upserts with MERGE

```sql
BEGIN;
MERGE INTO analytics.orders
USING analytics.stage_orders s
ON analytics.orders.id = s.id
WHEN MATCHED THEN UPDATE SET status = s.status, updated_at = s.updated_at
WHEN NOT MATCHED THEN INSERT (id, status, updated_at) VALUES (s.id, s.status, s.updated_at);
TRUNCATE analytics.stage_orders;   -- note: TRUNCATE commits the transaction
END;
```

Deduplicate the staging table first: MERGE fails when several source rows match the same
target row. Large MERGEs leave deleted rows behind until vacuum.

## UNLOAD (export to S3)

```sql
UNLOAD ('SELECT id, status, created_at FROM public.orders WHERE created_at >= ''2026-10-01''')
TO 's3://bucket/exports/orders_'
IAM_ROLE '<role-arn>'
FORMAT PARQUET
PARTITION BY (status)
ALLOWOVERWRITE;
```

Double the single quotes inside the query string. Add `ENCRYPTED KMS_KEY_ID '<arn>'` unless
the bucket enforces default encryption.
