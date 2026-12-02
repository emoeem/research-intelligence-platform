# 01 - Current Architecture

## Control and execution plane

- Rust workspace: domain, database, audit, resource, search, quality, tool
  registry/engine, runtime gateway, context broker, plugin registry/runtime,
  workflow, agent, research, MCP and report crates.
- Python workers: parsing, embedding, evaluation, catalog, security and source
  synchronization capabilities.
- React 19/Vite workbench: existing research and workflow surfaces.
- `apps/server/rp_server.py`: HTTP API and local authorization bridge.

## Data plane

- SQLite is the operational and trace plane.
- PostgreSQL is the production-scale intelligence/indexing plane.
- `migrations/` contains the additive SQLite migration chain.
- `migrations_pg/` contains PostgreSQL migrations.
- Evidence and Artifact remain distinct entities.

## Asset registries

- Tool manifests: `manifests/tools/`
- Plugin manifests: `manifests/plugins/`
- Rulepacks: `rulepacks/`
- Knowledge source plans and reports: `docs/phase6/`, `docs/rip3/`
- Skills: repository and RTIS skill trees

## Core data flow

User task -> Agent/Workflow -> Context Broker -> Tool Engine -> Artifact/Evidence
-> Verification/Synthesis -> Citation -> Quality evaluation -> Research report
