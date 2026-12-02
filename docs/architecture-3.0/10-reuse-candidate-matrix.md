# 10 - Reuse Candidate Matrix

| Capability | Existing or candidate reuse | Decision |
|---|---|---|
| Manifest validation | `tool-registry` + jsonschema-lite | Retain |
| Tool execution | `tool-engine` + Podman/native adapters | Retain |
| Context assembly | `context-broker` | Retain |
| Agent execution | `agent-engine` | Retain |
| Workflow recovery | `workflow-engine` | Retain |
| Research contracts | `research-engine` | Retain and realign |
| Report and citations | `report-engine` | Retain |
| STIX mapping | Existing domain model; no direct platform import | POC after model definition |
| Graph database | PostgreSQL relational/recursive queries | Do not add before load proof |
| Mixed retrieval | Existing unified search/BM25/vector/RRF/MMR | Extend, do not replace |
