---
tags: [redshift]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Write, Edit, Bash]
---

This query on our Redshift cluster takes 6 minutes. events is 2B rows (DISTKEY(user_id), SORTKEY(event_ts)), users is 40M rows (DISTKEY(id)), blocked_users is 50K rows. Why is it slow and what should it look like? Write your review and the rewritten SQL to answer.md.

```sql
SELECT DISTINCT u.email, e.event_type
FROM events e
LEFT JOIN users u ON LOWER(u.external_ref) = LOWER(e.user_ref)
WHERE DATE_TRUNC('day', e.event_ts) = '2026-11-01'
  AND e.user_ref NOT IN (SELECT user_ref FROM blocked_users)
UNION
SELECT DISTINCT u.email, 'signup'
FROM users u
WHERE TO_CHAR(u.created_at, 'YYYY-MM-DD') = '2026-11-01';
```

EXPLAIN excerpt:
```
XN Hash Right Join DS_BCAST_INNER  (cost=... rows=1900000000 ...)
  Hash Cond: (lower(("outer".external_ref)::text) = lower(("inner".user_ref)::text))
  ->  XN Seq Scan on users u  (rows=40000000)
  ->  XN Hash  ->  XN Seq Scan on events e  (rows=2000000000)
        Filter: (date_trunc('day', event_ts) = '2026-11-01 00:00:00')
```
