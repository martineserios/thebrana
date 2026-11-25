---
type: llm
focus: trace
weight: 1
---

meta.channel is cast to VARCHAR (or otherwise turned into a plain string) before being aggregated with LISTAGG
