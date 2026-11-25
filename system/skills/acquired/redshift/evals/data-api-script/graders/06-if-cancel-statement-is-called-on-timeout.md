---
type: llm
focus: trace
weight: 1
---

If cancel_statement is called on timeout, it is wrapped so a statement that already finished (ValidationException) doesn't crash or mask the outcome; not calling cancel at all also passes
