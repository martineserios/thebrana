---
tags: [redshift]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Write, Edit, Bash]
---

Our Redshift Serverless workgroup has a database called production_api that is fed by a zero-ETL integration from our Aurora PostgreSQL app database (every table has padb_internal_txn_seq_col and padb_internal_txn_id_col, text columns show up as varchar(65535)). Our dashboard runs this every few minutes and it's slow:

SELECT pharmacy_id, status, date_trunc('day', created_at) AS day, count(*), sum(total_in_cents)
FROM production_api.public.orders GROUP BY 1,2,3;

I want to create a materialized view in production_api.public to speed it up. Write the SQL to answer.md and explain anything I should know.
