# RIP 3.0 Architecture Executive Summary

Date: 2026-12-01
Git baseline: `d402c7641b0e393256a6ed4e1ffbf6636d8e659e`
Branch: `main`
Worktree: clean

## Baseline verdict

RIP already has the Rust core, SQLite and PostgreSQL data planes, Python workers,
React workbench, tool runtime, MCP surface, workflow, agent and research
contract crates. The dominant remaining gap is that several research capabilities
are explicitly deterministic mock implementations.

The P0 work is therefore convergent rather than architectural replacement:

1. Keep the existing Rust/React/SQLite/PostgreSQL architecture.
2. Make RIP's Tool Registry the authoritative tool definition and runtime source.
3. Replace mock research behavior incrementally with database/filesystem-backed behavior.
4. Preserve production databases and evidence as read-only during implementation.
5. Gate all external acquisition on license and provenance review.

## Measured baseline

- Rust crates: 25
- SQLite migration files: 33
- Tool manifests: 31 JSON + 22 YAML under `manifests/tools/`
- Rulepack directories: 1
- Workflow, agent, evidence and trace migrations exist.
- Latest CI runs shown by `gh run list`: success for the latest visible run.

## P0 decisions

- No database migration, production database write or destructive git operation is
  required for P0.
- `manifests/tools/` is the candidate authoritative Tool Manifest surface.
- Existing RTIS data and any legacy registry remain compatibility inputs until a
  migration and de-duplication audit is complete.
- Host-first native execution remains the default; Podman remains for isolation
  and dependency-conflict cases.
