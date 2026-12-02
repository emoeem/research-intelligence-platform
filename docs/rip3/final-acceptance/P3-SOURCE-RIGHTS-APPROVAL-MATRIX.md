# P3 Source Rights Approval Matrix

Date: 2026-12-01  
Status: **PARTIAL — no blanket license assumptions**

| Source | Rights finding | Permitted handling now | Decision |
|---|---|---|---|
| MITRE ATT&CK Enterprise v20.1 | Pinned upstream release/commit and source hash reviewed; ATT&CK source approval exists for the fixed catalog snapshot | Metadata-only catalog ingestion under the recorded rights decision; preserve release, commit, URI and hash | APPROVED for the recorded snapshot/scope only |
| SecLists | Repository-level MIT license does not establish identical rights for every contributed payload/file | Preserve repository commit and per-file hashes; metadata/resource registry only until item-level provenance/rights are resolved | HOLD for bulk content ingestion |
| OSV | Dataset producers and upstream feeds may have distinct rights; a single blanket dataset license is not established | Source metadata, producer, dataset version, retrieval time and hash; no broad redistribution assumption | HOLD pending dataset-level review |
| Atomic Red Team | Repository license is MIT; test content includes executable commands and procedures | Metadata/catalog records only; no automatic execution, command copying or mass execution | CONDITIONAL metadata-only |
| Sigma | Detection Rule License 1.1; attribution and per-rule source/license metadata required | Import only items with preserved URI, author, license and version; missing attribution rejects the item | CONDITIONAL per-item approval |
| HackTricks | Current rights basis is insufficient for copying/indexing body content | Store official URL and source metadata only; no copied excerpts or full-text indexing | HOLD |
| Nuclei templates | Template-level provenance and licensing must remain distinct from Nuclei engine license | Pin template commit, per-template path/hash/license and review state; do not treat engine MIT as template permission | Per-template review required |

## Mandatory Source Rights Gate

Official source validation → dataset/item rights review → attribution rules → release/commit pin → content hash → per-item provenance → ingestion permission → parser validation → candidate ingestion → quality review → human approval → publication.

A source being technically parseable or having a repository-level license is not sufficient for content ingestion. Unapproved sources remain quarantined/metadata-only and must not enter full-text or semantic search.
