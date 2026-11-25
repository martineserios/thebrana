# SUPER and PartiQL — JSON in Redshift

`SUPER` holds schemaless values (objects, arrays, scalars; up to 16 MB each). Query it with
PartiQL navigation, not Postgres `jsonb` operators.

## Getting data in

```sql
SELECT JSON_PARSE('{"a":1,"tags":["x","y"]}');      -- string -> SUPER
SELECT JSON_SERIALIZE(payload) FROM t;              -- SUPER -> string
SELECT CAN_JSON_PARSE(raw) FROM staging;            -- validate before parsing
```

`COPY ... FORMAT JSON 'noshred'` loads whole documents into a SUPER column; zero-ETL maps
`jsonb`/`json`/arrays to SUPER automatically.

## Navigation

```sql
SELECT payload.customer.id,          -- object path (dot)
       payload.items[0].sku,         -- array index (0-based)
       payload."Order-Id"            -- quote odd attribute names
FROM public.events;
```

- A missing path returns **NULL**, not an error (lax semantics) — typos fail silently.
  Sanity-check a path with `COUNT(payload.x)` vs `COUNT(*)`.
- Attribute names are matched **lowercased by default**, so camelCase JSON keys
  (`customerId`) are not found by `payload.customerId`. Enable case sensitivity for the session
  (`enable_case_sensitive_identifier`, or the SUPER-specific
  `enable_case_sensitive_super_attribute` on current versions) and quote the path
  (`payload."customerId"`). Zero-ETL warehouses already run case-sensitive. Verify with a
  `COUNT(path)` probe — a wrong-case path returns NULL, not an error.
- Navigated values are still `SUPER` (dynamically typed). **Cast before joining,
  aggregating or returning** — `payload.amount::DECIMAL(12,2)`, `payload.status::VARCHAR` —
  so types are explicit, joins hit typed columns, and string values come back without JSON
  quoting. A number stored as a JSON string (`"42"`) does not equal `42` until cast.
- Type checks: `JSON_TYPEOF(v)`, `IS_OBJECT(v)`, `IS_ARRAY(v)`, `IS_VARCHAR(v)`,
  `IS_INTEGER(v)`, `IS_DECIMAL(v)`; `GET_ARRAY_LENGTH(arr)`.

## Unnesting arrays and objects

```sql
-- One row per array element; the alias after AT gives the index
SELECT e.id, item.sku::VARCHAR AS sku, idx
FROM public.events e, e.payload.items AS item AT idx;

-- Keep rows with empty/missing arrays: unnest in a subquery and LEFT JOIN back,
-- because the comma-join drops parents with no elements.

-- One row per key/value of an object
SELECT e.id, k, v
FROM public.events e, UNPIVOT e.payload.attributes AS v AT k;
```

Unnesting multiplies rows — aggregate back to the parent grain before joining other tables
(same fan-out rule as `query-authoring.md` §4).

## Performance

- A SUPER column is one value per row: filtering on `payload.status` reads and navigates the
  whole document for every row, and zone maps can't prune on a nested path.
- For attributes you filter, join or group on repeatedly, **extract typed columns** once — in
  an MV, CTAS or at load:

```sql
CREATE MATERIALIZED VIEW rpt.mv_event_facts
  SORTKEY (event_ts)
  AUTO REFRESH YES
AS
SELECT id,
       payload.customer.id::BIGINT        AS customer_id,
       payload.status::VARCHAR(32)        AS status,
       payload.amount::DECIMAL(12,2)      AS amount,
       created_at                         AS event_ts
FROM public.events;
```

- Prefer SUPER navigation over the older text functions (`JSON_EXTRACT_PATH_TEXT`), which
  re-parse a string per row; those take a VARCHAR, so on SUPER you'd need
  `JSON_SERIALIZE(col)` first — a sign to use navigation instead.
- Large documents and wide arrays inflate memory per row; select the paths you need, not
  the whole SUPER, in intermediate steps.
