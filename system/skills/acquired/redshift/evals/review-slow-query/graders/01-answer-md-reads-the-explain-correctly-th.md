---
type: llm
focus: trace
weight: 1
---

answer.md reads the EXPLAIN correctly: the broadcast (DS_BCAST_INNER) hashed side is events (~2B rows), and the 1.9B figure is the join's estimated output
