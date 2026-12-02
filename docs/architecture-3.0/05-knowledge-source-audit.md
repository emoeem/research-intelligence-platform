# 05 - Knowledge Source Audit

No live production knowledge database was modified in P0.

The current baseline must be remeasured from `platform*.db` and
`integrations/rtis/knowledge.db` using read-only commands. Historical handoff
counts are not to be treated as current facts:

- prior search-index, KSE and M10 numbers require a fresh read-only recount
- a source license or official URL does not confer content correctness
- community and official sources require separate trust and review states
