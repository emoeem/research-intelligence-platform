# 03 - Database Schema Audit

## SQLite baseline

The migration chain includes:

- base entities: Resource, Knowledge, Evidence, Tool, Skill and Review
- tool execution, artifacts and runtime
- agent memory and control
- workflow definition, run and checkpoint
- trace correlation across audit/tool/artifact/evidence/agent entities
- research plans and evidence
- knowledge source and source review

The base `evidence` table is the authority for Evidence records:

- `evidence_id`
- `evidence_type`
- `storage_ref`
- `content_hash`
- `captured_at`
- `captured_by`
- `task_ref`
- provenance and lifecycle fields

## PostgreSQL

PostgreSQL migrations and the production database remain separate. P0 made no
database writes and did not copy or alter credential-bearing production evidence.
