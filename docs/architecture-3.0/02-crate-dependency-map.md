# 02 - Rust Crate Dependency Map

Primary Rust crates:

- `domain`: IDs and shared domain types.
- `tool-registry`: manifests, JSON Schema-lite, canonical hashing.
- `tool-engine`: execution adapters and tool-run lifecycle.
- `runtime-gateway`: node health and runner submission.
- `context-broker`: bounded context assembly and provenance.
- `agent-engine`: agent runs and memory.
- `workflow-engine`: workflow definitions and resumable execution.
- `research-engine`: seven research capability contracts.
- `report-engine`: report IR, citation and quality gates.
- `unified-search`: federated search interfaces.
- `intel-db`: intelligence database maintenance.

Research Engine currently exposes typed request/result contracts and a CLI but
contains explicit fixed-pipeline and mock behavior in
`crates/research-engine/src/capabilities/`. P1 must replace behavior while
preserving contracts.
