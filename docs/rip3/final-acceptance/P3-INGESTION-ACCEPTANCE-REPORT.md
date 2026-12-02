# P3 Ingestion Acceptance Report

Date: 2026-12-01  
Status: **PARTIAL — source gate design and ATT&CK snapshot accepted; remaining source imports are rights-gated**

## Accepted

- MITRE ATT&CK v20.1 fixed snapshot: source version/commit and SHA-256 are pinned; source rights are approved for the recorded metadata-only scope.
- STIX decoder path checks source rights before submitting a ToolRun.
- Knowledge source identity and assessment are separate; source review history is append-only.
- Evidence-backed relation approval requires a current source snapshot with URI, SHA-256 and APPROVED source assessment.
- The generic STIX interoperability worker added in this batch does not write to PostgreSQL and cannot bypass the Source Rights Gate.

## Deferred / blocked

- SecLists bulk content: item-level provenance and rights not established.
- OSV broad dataset ingestion: dataset producer and redistribution rights not fully established.
- Atomic Red Team: metadata-only catalog can be considered; executable tests remain non-executable by default and need per-source approval.
- Sigma: per-rule attribution/license fields and item-level approval required.
- HackTricks: full text and excerpts remain on HOLD.
- Nuclei templates: per-template license/provenance must be checked independently of the engine license.

## Required next steps

1. Add/verify source manifests for each dataset with immutable upstream version and per-item hashes.
2. Add item-level rights/attribution fields to ingestion candidates and reject missing values.
3. Run dry-run parser/normalization and idempotency checks in an isolated workspace.
4. Review source quality and item-level license decisions before human approval.
5. Verify published records are searchable only after approval; verify rollback removes index visibility without deleting audit history.

No unapproved source was bulk-ingested during this execution.
