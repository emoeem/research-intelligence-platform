# P4 Relation Mapping and Skill Graph Acceptance

Date: 2026-12-01
Status: PARTIAL

> Superseded for the latest ATT&CK graph-projection state by
> final-acceptance/P4-RELATION-MAPPING-REPORT.md. The earlier sections below
> document the prior checkpoint (catalog-only ATT&CK projection); the latest
> continuation now verifies 2,767 typed non-Evidence entities, 21,663
> Evidence-backed candidate relations, zero unresolved active endpoints and
> zero unsupported active relationships. The older statements that ATT&CK
> relationship ingestion was not implemented are historical.

## Existing model

PostgreSQL migrations V0011, V0012 and V0013 provide:

- Cross-authority knowledge entity references.
- Knowledge relation records with relation type, direction, confidence, validity and review state.
- Relation-to-Evidence links and evidence roles.
- Entity source records and source assessments.
- First-class Skill identity and Skill-to-entity mapping.

The relation workflow is intentionally candidate-first. A discovered relationship is not an approved fact. Approval requires current source/Evidence context and an explicit review decision. Skill-to-Tool associations are not auto-approved from keyword similarity.

## Verification executed

A disposable PostgreSQL 17.11 container was started from the pinned local image:

`localhost/rip-pg17:latest@sha256:229189e4c66a2eb8ddd1fcf4bc08ee4726cacd8aee7445ec3c6f1499a357ef45`

No existing PostgreSQL service or production database was used.

| Test target | Result |
|---|---:|
| `unified_knowledge_relations` | 3/3 passed |
| `skill_entity_mapping` | 3/3 passed |

The tests cover candidate relation creation, current Evidence requirements before approval, source snapshot immutability, relation validity and non-automatic Skill-to-Tool approval.

The temporary container and its data volume were removed after the tests.

## ATT&CK relationship status

The v20.1 Enterprise ATT&CK bundle contains relationship objects, but the current RIP ingestion path projects active `attack-pattern` catalog entries only. It does not yet ingest the source `relationship` objects into the PostgreSQL graph with Evidence links.

The 706 active technique count is reconciled separately in:

`P4-ATTACK-COUNT-RECONCILIATION-2026-12-01.md`

That count acceptance must not be mistaken for relationship-graph import acceptance.

## STIX interoperability gap

The current `rip.knowledge.stix.decode` ToolRun path is a pinned-source ATT&CK decoder, not a general STIX 2.1 import/export service.

Still required:

1. General STIX Bundle validation and import, including SDO/SRO/SCO handling.
2. Stable mapping from STIX IDs and external references to RIP entity refs.
3. Relationship object import as candidate graph edges with source provenance and Evidence context.
4. Explicit handling of markings, revoked/deprecated objects, custom properties and unsupported object types.
5. Export of approved entities and approved Evidence-backed relationships to a STIX 2.1 Bundle.
6. Re-parse exported bundles with OASIS `stix2` 3.0.2 and verify semantic round-trip.
7. API and browser workflows for import preview, review, publish and export.

No speculative mapping should silently coerce an unsupported RIP entity into an unrelated STIX object type. Unsupported mappings must be reported and omitted or preserved as a documented custom extension.

## Conclusion

Existing PostgreSQL relation and Skill mapping contracts pass isolated integration tests. ATT&CK source count and decoder ingestion are accepted for v20.1. General STIX Import/Export and ATT&CK relationship ingestion remain P4 blockers.


## Latest execution update (2026-12-01)

- Added `workflow` and `verification_rule` to the stable `KnowledgeEntityType`
  vocabulary and PostgreSQL migration `V0019__skill_workflow_verification_graph.sql`.
- Extended Skill candidate mapping to accept Workflow and VerificationRule
  targets; both paths create candidate-only `REFERENCES` relations and link
  immutable Evidence. They are not auto-approved.
- Re-ran PostgreSQL integration tests against a disposable pinned PG17 container:
  `unified_knowledge_relations` 3/3, `skill_entity_mapping` 3/3,
  `donor_governance` 2/2, `phase7_maintenance` 8/8. The two latter suites
  now serialize tests that share fixed workspace/trigger state.
- Added generic offline STIX 2.1 import/export Worker `rip.knowledge.stix.interop`
  with real ToolRun dispatch. Import preserves object fields, relationships,
  external references, markings and custom properties; export validates and
  reparses the generated Bundle. Worker tests 8/8 and orchestrator ToolRun
  round-trip tests 3/3 pass.
- This closes the generic STIX format-conversion ToolRun slice only. Imported
  objects are not yet projected into RIP graph identities; ATT&CK Relationship
  ingestion and export from approved graph state remain open.
- Full details: `final-acceptance/P4-RELATION-MAPPING-REPORT.md` and
  `final-acceptance/P4-STIX-INTEROPERABILITY-REPORT.md`.
