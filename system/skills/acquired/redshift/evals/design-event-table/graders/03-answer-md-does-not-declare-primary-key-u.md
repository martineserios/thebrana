---
type: llm
focus: trace
weight: 1
---

answer.md does not declare PRIMARY KEY/UNIQUE unconditionally: it either omits them or warns that Redshift trusts unenforced constraints and declares them only when the load guarantees uniqueness
