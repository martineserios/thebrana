---
tags: [redshift]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Write, Edit, Bash]
---

Redshift. I need a monthly report per pharmacy for 2026: number of orders, total amount paid in dollars, and number of shipments. Tables: orders(id, pharmacy_id, created_at timestamp, total_in_cents int, ... 26 columns), order_payments(id, order_id, amount_in_cents int, status varchar, created_at) — an order can have several payments, only status = 'paid' counts; order_shipments(id, order_id, created_at) — an order can have several shipments. orders has ~120M rows, SORTKEY(created_at). Write the query in answer.md and explain briefly why it's written that way.
