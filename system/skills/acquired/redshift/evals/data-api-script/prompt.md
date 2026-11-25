---
tags: [redshift]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Write, Edit, Bash]
---

Write a Python function (boto3) that runs a SELECT on our Redshift Serverless workgroup `analytics-prod`, database `prod`, filtering by a pharmacy_id passed in by the caller, waits for it to finish, and returns all rows as a list of dicts even when there are many pages. No JDBC/psycopg — we only have IAM access. Put the code in answer.md.
