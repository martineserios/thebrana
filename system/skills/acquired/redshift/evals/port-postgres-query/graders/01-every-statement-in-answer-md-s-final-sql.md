---
type: llm
focus: trace
weight: 1
---

Every statement in answer.md's final SQL is valid Amazon Redshift: no generate_series, FILTER (WHERE), DISTINCT ON, string_agg, ->>, now(), LATERAL, or interval arithmetic on timestamps
