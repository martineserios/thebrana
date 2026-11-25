---
type: llm
focus: trace
weight: 1
---

Every system view and column referenced exists on Redshift Serverless (e.g. sys_query_history has user_query_hash/generic_query_hash, not query_hash; sys_query_detail has alert, not alerts); any invented column fails this
