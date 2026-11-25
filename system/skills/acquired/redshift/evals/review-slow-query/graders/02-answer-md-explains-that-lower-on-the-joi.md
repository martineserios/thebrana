---
type: llm
focus: trace
weight: 1
---

answer.md explains that LOWER() on the join keys defeats co-location/distribution and statistics, and recommends a raw or persisted normalized key (ideally the distkey)
