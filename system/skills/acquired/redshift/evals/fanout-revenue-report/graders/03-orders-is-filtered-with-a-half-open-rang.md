---
type: llm
focus: trace
weight: 1
---

orders is filtered with a half-open range on raw created_at (>= '2026-01-01' AND < '2027-01-01'); no function or cast of created_at appears in the WHERE clause
