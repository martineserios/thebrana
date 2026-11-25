---
type: llm
focus: trace
weight: 1
---

The order count is computed at order grain (COUNT(*) or COUNT(DISTINCT o.id) over orders, not inflated by child rows)
