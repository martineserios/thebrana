---
tags: [redshift]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Write, Edit, Bash]
---

We're creating a new Redshift table for app click events: ~2 billion rows, growing 10M/day. Columns: an event id, session_id (bigint), user_id (bigint), event_name (about 80 distinct values), page_url (up to ~1500 chars), properties (JSON), occurred_at (timestamp, UTC). Almost every query filters on a date range of occurred_at, and the heaviest queries join to the sessions table (300M rows) on session_id; some join to a tiny event_catalog table (80 rows) on event_name. Give me the CREATE TABLE (and anything you'd change about sessions/event_catalog) in answer.md with the reasoning.
