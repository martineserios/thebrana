---
type: llm
focus: trace
weight: 1
---

The orders table is not joined or filtered through a function/cast of created_at (e.g. ON o.created_at::date = d.d is a fail); either orders is pre-aggregated by day with a raw-created_at range filter, or the join uses a raw-column range
