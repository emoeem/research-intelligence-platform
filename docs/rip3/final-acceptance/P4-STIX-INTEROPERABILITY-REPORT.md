# P4 STIX Interoperability Report

Date: 2026-12-01  
Status: **PARTIAL — STIX 2.1 format Import/Export and pinned ATT&CK typed graph projection are verified; generic typed graph import and approved graph export remain**

## Generic STIX 2.1 Import/Export

- Manifest: rip.knowledge.stix.interop
- Worker: workers/python/stix_interop_worker.py
- Orchestrator entry points: register_stix_interop_tool, run_stix_interop_tool
- Library: OASIS stix2==3.0.2, already hash-locked.
- Runtime: Python Worker Protocol v1, no host environment inheritance, bounded input/object/output limits.

Import validates serialized STIX 2.1 Bundles, rejects duplicate JSON keys/IDs and malformed objects, preserves STIX properties, external references, markings, custom properties and relationships, and reports absent relationship endpoints without fabricating them.

Export validates supported STIX 2.1 objects, rejects missing/duplicate IDs and unsupported types, constructs a Bundle, reparses it with stix2, and returns the serialized Bundle and SHA-256. Supported object families include Vulnerability, Attack Pattern, Malware, Tool, Indicator, Report and Relationship plus common supporting types.

## Pinned ATT&CK graph projection

- Existing rip.knowledge.stix.decode Manifest is now version 0.1.2.
- Existing fixed-file decoder ToolRun returns both the original ATT&CK attack-pattern catalog and a separate metadata-only graph_objects allowlist.
- Typed entity mapping now includes Attack Pattern, Campaign, Course of Action, Detection Strategy, Malware, Security Tool and Threat Actor. Existing identity types remain available for Vulnerability and other supported entities.
- Relation mapping preserves DETECTS, USES, USES_TOOL, SUBTECHNIQUE_OF and MITIGATED_BY semantics, including direction reversal for mitigates.
- PostgreSQL V0022 adds campaign and detection_strategy entity types.
- Graph projection is not a generic arbitrary-Bundle ingestion API. It only accepts the pinned local ATT&CK package through the existing rights-checked decoder path.
- The source-rights gate requires exact APPROVED rights, metadata_only storage scope, pinned commit and attribution text. It stores no descriptions, indicator patterns, or executable content.
- Projection creates typed entity references, hashed Evidence identities and candidate relations. It does not approve sources or relations.
- CLI: `rp-graph project --db <runtime DB>` (binary `crates/plugin-orchestrator/src/bin/rp-graph.rs`). Target PostgreSQL is selected by `RP_PG_DSN` and the command refuses with `pg_dsn_missing` when it is unset. An earlier revision of this report named `rp-plugin --db <db> stix-project --confirm`; that subcommand does not exist and the claim was corrected on 2026-12-01.

## Real isolated projection evidence

Against a disposable PostgreSQL 17 instance, the pinned 55,277,605-byte ATT&CK Enterprise v20.1 package produced:

- 24,760 input STIX objects.
- 2,767 typed non-Evidence entity identities: 706 Attack Pattern, 57 Campaign, 268 Course of Action, 706 Detection Strategy, 748 Malware, 95 Security Tool and 187 Threat Actor.
- 21,663 Evidence identities, 21,663 candidate relations and 21,663 Evidence links.
- Relation counts: 706 DETECTS; 1,477 MITIGATED_BY; 26 REFERENCES; 479 SUBTECHNIQUE_OF; 18,419 USES; 556 USES_TOOL.
- Zero unresolved active endpoints and zero unsupported active relationships.
- 159 relationships referencing revoked/deprecated endpoints were explicitly skipped; 171 revoked/deprecated STIX objects were skipped.
- Zero approved relations.
- A repeated projection reused all 21,663 candidates and added no duplicate Evidence links.

The exact upstream commit and bundle hash are recorded in P4-RELATION-MAPPING-REPORT.md.

## Tests

- Python decoder + interop Worker tests: 15/15 passed.
- Orchestrator STIX ToolRun tests: 6/6 passed, including source-rights denial, versioned Manifest upgrade, generic Import/Export round-trip and pinned ATT&CK graph projection.
- PostgreSQL graph relation tests: 4/4 passed against disposable PG17.
- Research Engine Evaluator tests: 25/25 passed.
- Workspace cargo check and Clippy --all-targets -- -D warnings: passed.
- CLI guard: missing --confirm rejected; missing source rights rejected before graph projection.

## Remaining limitations

This does not yet implement general STIX-to-RIP typed graph projection for arbitrary bundles, all STIX relationship families, complete CWE/CAPEC/Sigma/Atomic/Nuclei/PoC mappings, approved RIP graph export, or end-to-end API/browser graph governance. The format worker and pinned ATT&CK projection are separate stages with separate authorization gates.
