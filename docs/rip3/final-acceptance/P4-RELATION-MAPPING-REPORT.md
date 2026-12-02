# P4 Relation Mapping Report

Date: 2026-12-01  
Status: **PARTIAL — pinned ATT&CK metadata graph is projected into the PRODUCTION graph database with a recorded rights decision, and candidate→approved review is reachable through an audited operator CLI; cross-source mapping, approved-state STIX export and the browser review surface remain**

## Existing graph foundation

- Knowledge entity identity is separate from owning fact stores.
- Relation creation is candidate-first and idempotent.
- Relation metadata carries type, source, confidence and validity window.
- Relation Evidence is linked to an immutable Evidence entity source snapshot.
- Approval requires at least one current, hashed, URI-backed Evidence source whose source assessment is APPROVED.
- Source assessment changes can demote or reject dependent approved relations; review events are retained.
- Skill mapping candidates preserve Evidence and are not automatically approved.

## Implemented in this continuation

- PostgreSQL V0020 introduced the initial STIX entity types; V0022 extends the typed identity set with campaign and detection_strategy.
- PostgreSQL V0021 adds USES and SUBTECHNIQUE_OF without collapsing ATT&CK semantics into RELATED_TO.
- STIX decoder Manifest rip.knowledge.stix.decode is now version **0.1.2**. It retains the legacy ATT&CK technique catalog output and adds a strict metadata-only graph allowlist for attack-pattern, vulnerability, malware, tool, intrusion-set, indicator, course-of-action, campaign, x-mitre-detection-strategy and relationship objects. Descriptions, indicator patterns and executable content are not copied into graph projection data.
- The decoder handles standard STIX objects and custom STIX dictionaries through the same allowlisted projection path; custom properties are preserved only when explicitly whitelisted.
- project_pinned_attack_stix_graph_candidates uses the existing pinned-source decoder ToolRun. It requires the exact source-rights record to be APPROVED, metadata_only, commit-pinned and attribution-complete before opening the PostgreSQL graph writer.
- Entity identities and object hashes are registered from whitelisted STIX metadata. Every projected relationship gets an Evidence identity, canonical source URI, source version/commit, object SHA-256, bundle SHA-256, license and attribution metadata.
- STIX semantics are mapped explicitly: uses → USES or USES_TOOL; detects → DETECTS; subtechnique-of → SUBTECHNIQUE_OF; mitigates → MITIGATED_BY with endpoint reversal; revoked-by → SUPERSEDES with endpoint reversal; plus typed mappings for exploits, targets, derived-from, remediates, attributed-to and related relationship families.
- Relationships pointing to revoked/deprecated endpoints are counted separately as inactive_endpoint_relationships_skipped; they are not misreported as unexplained missing endpoints.
- Existing reviewed relations are not silently augmented. New relations remain CANDIDATE; source rights approval never auto-approves graph facts.
- Explicit CLI entry: `rp-graph project --db <runtime DB>`. It writes to `RP_PG_DSN` and fails closed with `pg_dsn_missing` when that variable is unset, because `intel_db::PgConfig::default()` would otherwise target `127.0.0.1:5432`. `rp-graph rights-set` / `rights-show` / `ingest` complete the operator path. (The earlier text of this report named `rp-plugin ... stix-project --confirm`; that subcommand never existed and the claim was corrected.)

## Real pinned ATT&CK v20.1 isolated projection

The 55,277,605-byte pinned enterprise-attack.json (commit f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7, SHA-256 539a843a7b53ed9749740b2123dddae3726b1a4831841c32aca740b011b910b5) was decoded through the existing real ToolRun and projected into a disposable PostgreSQL 17 database.

- Input STIX objects: **24,760**
- Mapped non-Evidence entities: **2,767**
- Evidence identities: **21,663**
- Candidate relations: **21,663**
- Evidence links: **21,663**
- Unresolved active endpoints: **0**
- Unsupported active relationships: **0**
- Relationships skipped because one endpoint was revoked/deprecated: **159**
- Revoked/deprecated STIX objects skipped: **171**
- Approved relations: **0**

| Entity type | Count |
|---|---:|
| Attack Pattern | 706 |
| Campaign | 57 |
| Course of Action | 268 |
| Detection Strategy | 706 |
| Malware | 748 |
| Security Tool | 95 |
| Threat Actor | 187 |
| **Mapped non-Evidence entities** | **2,767** |

| Relation type | Candidate count |
|---|---:|
| DETECTS | 706 |
| MITIGATED_BY | 1,477 |
| REFERENCES | 26 |
| SUBTECHNIQUE_OF | 479 |
| USES | 18,419 |
| USES_TOOL | 556 |
| **Total** | **21,663** |

- Every candidate relation has an Evidence link.
- Re-running the projection is idempotent: the second pass creates zero relations and zero Evidence links and reuses all 21,663 candidates.
- All 21,663 relations remain CANDIDATE; no automatic approval occurred.
- The disposable PG container used tmpfs storage and was not a production database.

## Verification

- Python STIX decoder + interop Worker tests: **15/15 passed**.
- plugin-orchestrator --test stix_toolrun: **6/6 passed**, including rights-gate denial, versioned Manifest upgrade, generic Import/Export and real pinned ATT&CK projection.
- intel-db --test unified_knowledge_relations: **4/4 passed** against disposable PG17, including Campaign and Detection Strategy typed edges, USES, SUBTECHNIQUE_OF, MITIGATED_BY directionality, Evidence linkage, idempotency and candidate-only approval gate.
- Research Engine Evaluator tests: **25/25 passed** (7 unit + 18 capability-contract tests).
- cargo check --offline --workspace: passed.
- Workspace Clippy --all-targets -- -D warnings: passed.
- The live isolated P6 harness also passes 14/14 Playwright tests, including draft-plan creation, a human-gated Workflow Studio pause/resume/Trace journey, and a read-only T0 ToolRun through API, Tool Detail and Workflow Studio; details are in the P6 reports.

## Remaining

- Complete mappings for CWE, CAPEC, Nuclei Template, PoC, Sigma Rule, Atomic Test, Research Finding and other source-specific identities.
- Add source assessment review/publication workflows for projected Evidence records; source rights approval and relation factual approval remain separate decisions.
- Implement approved RIP graph → STIX 2.1 export and generic STIX Bundle → RIP typed graph projection for non-ATT&CK bundles.
- Complete API/browser graph workflows and production governance approval.

No relation was automatically approved by the new mapping paths.

## Production projection (2026-12-01, real database, not a rehearsal)

The isolated PG17 rehearsal above was the only evidence P4 had. The production
graph database now carries the same projection, obtained through the governed
operator path rather than from a test harness.

Source rights decision recorded in the production runtime database
(`migrations/platform.db`, schema 34) before anything was projected:

- reviewer `user:emo`, status `APPROVED`, scope `metadata_only`
- license `MITRE-ATTACK-License`
- evidence `https://github.com/mitre-attack/attack-stix-data/blob/f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7/LICENSE.txt`
- evidence SHA-256 `738144f7fb054722a4ef9d3367c51710341dc12fc574c6ac3a41daaaecd8bf5e`
  (re-fetched from the pinned commit and hashed locally; it matches the digest
  recorded in `RIP3-COMPREHENSIVE-CAPABILITY-STATUS.md`)
- attribution text carried verbatim from the pinned LICENSE:
  `© 2026 The MITRE Corporation. This work is reproduced and distributed with the permission of The MITRE Corporation.`

The decision is duplicated into the append-only
`knowledge_source_rights_review_log` as `UNREVIEWED → APPROVED`.

Projection command and result (`RP_PG_DSN` → `rip_platform` on
`127.0.0.1:55432`, refinery 22):

```
$ rp-graph project --db migrations/platform.db
{"candidate_relations_created":21663,"candidate_relations_reused":0,
 "evidence_links_created":21663,"inactive_endpoint_relationships_skipped":159,
 "input_objects":24760,"mapped_entities":2767,"relation_review_status":"CANDIDATE",
 "reviewed_relations_skipped":0,"revoked_or_deprecated_objects_skipped":171,
 "rights_scope":"metadata_only","source_bytes":55277605,
 "source_commit":"f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7",
 "source_sha256":"539a843a7b53ed9749740b2123dddae3726b1a4831841c32aca740b011b910b5",
 "unresolved_endpoints":0,"unsupported_relationships":0,"write_performed":true}
```

Re-running the same command proves idempotency on the real database:

```
{"candidate_relations_created":0,"candidate_relations_reused":21663,
 "evidence_links_created":0, ... }
```

Post-projection state read back with `psql`:

| Measure | Value |
|---|---:|
| Non-Evidence entities from `knowledge.attack-stix` | 2,767 |
| Evidence identities from `knowledge.attack-stix` | 21,663 |
| Relations with `relation_source = stix2.1:knowledge.attack-stix:0.1.2` | 21,663 |
| Evidence links for those relations | 21,663 |
| Approved relations | **0** |

| Entity type | Count |
|---|---:|
| malware | 748 |
| attack_pattern | 706 |
| detection_strategy | 706 |
| course_of_action | 268 |
| threat_actor | 187 |
| security_tool | 95 |
| campaign | 57 |

| Relation type | Count |
|---|---:|
| USES | 18,419 |
| MITIGATED_BY | 1,477 |
| DETECTS | 706 |
| USES_TOOL | 556 |
| SUBTECHNIQUE_OF | 479 |
| REFERENCES | 26 |

The catalog surface was ingested through the same rights gate and the same
pinned ToolRun decoder:

```
$ rp-graph ingest --db migrations/platform.db --manifest manifests/plugins/knowledge.attack-stix.json
{"changed":0,"corpus_id":"attack-stix","counts":{"catalog_entry":706},"dry_run":false,
 "filtered":{},"plugin_id":"knowledge.attack-stix","plugin_version":"0.1.2",
 "skipped":0,"skipped_by_kind":{},"total_bytes":0}
```

706 technique entries are stored as `DISCOVERED` with `body` length 0 — the
`metadata_only` scope strips the technique narrative while retaining
`item_key` (`T1001`, `T1001.001`, …), `title`, `source_url` and
`source_commit`. Nothing is auto-approved: every entry still needs the normal
review step before it becomes quotable knowledge.

What this closes: P4's "production rights record not written" gap and the
"projection verified only in an ephemeral database" gap.

What remains open for P4: approved-state STIX 2.1 export (round-tripping the
graph back out), cross-source relationship mapping beyond ATT&CK, and the
browser surface for review. The review *operation* itself is no longer a gap —
`rp-graph-review` performs it with an audited two-stage trail.

## Review path (closing the "CANDIDATE forever" gap)

Projection alone produced 21,663 candidate relations that nothing could ever
approve: `intel_db::knowledge_graph::review_entity_source` and
`decide_relation` existed, but only integration tests called them. A graph whose
only reachable state is CANDIDATE is not a knowledge graph, so the operator path
is now explicit in `crates/plugin-orchestrator/src/bin/rp-graph-review.rs`:

```
sources            [--source-system S] [--status ST] [--limit N]
relations          [--source S] [--relation-type T] [--status ST] [--limit N]
approve-source     --source-ref REF --license-status ST --reviewer ID --reason TEXT \
                   [--trust-class C] [--license EXPR] [--status OVERRIDE]
reject-source      --source-ref REF --license-status ST --reviewer ID --reason TEXT
quarantine-source  --source-ref REF --license-status ST --reviewer ID --reason TEXT
approve-relation   --relation REL --reviewer ID --reason TEXT
reject-relation    --relation REL --reviewer ID --reason TEXT
```

Design decisions worth recording:

- **Two stages, in order.** An evidence source must carry an APPROVED
  provenance assessment before a relation backed by it can be approved. The
  graph layer enforces this itself (`relation approval requires at least one
  current, hashed Evidence source`), and the CLI does not try to shortcut it.
- **No implicit DSN.** `RP_PG_DSN` is mandatory. Without it the tool exits 1
  with `pg_dsn_missing` instead of letting `intel_db::PgConfig::default()`
  target `127.0.0.1:5432`.
- **Argument errors first, then the DSN guard.** A malformed command has no
  side effect and is the operator's own mistake; sending them hunting for a
  DSN problem would be worse. Verified by
  `crates/plugin-orchestrator/tests/graph_review_cli.rs`.
- **Every refusal is one JSON object on stdout.** `{"ok":false,"code":…}` with
  exit 1 so a caller can branch without parsing prose. Exit 2 is reserved for
  usage. Successes are `{"ok":true,"command":…}`.
- **A rejection cannot invent a license.** Omitted `--trust-class` / `--license`
  reuse the values already recorded on the assessment row.

Executed end-to-end against a `CREATE DATABASE … TEMPLATE rip_platform` clone of
the production graph (dropped afterwards; production itself was not mutated):

```
$ rp-graph-review approve-source --source-ref kesrc-18ed18bd5f5de8f91609 \
    --trust-class OFFICIAL_PRIMARY --license MITRE-ATTACK-License \
    --license-status VERIFIED --reviewer user:emo --reason "…"
{"ok":true,"command":"source-approved","to_status":"APPROVED",
 "trust_class":"OFFICIAL_PRIMARY","license_status":"VERIFIED"}

$ rp-graph-review approve-relation --relation krel-18ed18bfc6a0dbd1bf11 \
    --reviewer user:emo --reason "…"
{"ok":true,"command":"approve-relation","to_status":"APPROVED"}
```

Read-back from the clone:

| Check | Result |
|---|---|
| `knowledge_entity_source_review_log` for reviewer `user:emo` | 2 rows `UNREVIEWED → APPROVED`, `OFFICIAL_PRIMARY`, `MITRE-ATTACK-License` |
| `knowledge_relations` APPROVED | 1 row, `krel-18ed18bfc6a0dbd1bf11`, type `DETECTS` |
| `knowledge_relation_review_log` | `CANDIDATE → APPROVED`, reviewer `user:emo`, reason recorded |
| Approving a relation whose evidence source is still `UNREVIEWED` | refused: `{"code":"review_failed","message":"invalid: relation approval requires at least one current, hashed Evidence source"}` |
| Control: `reject-relation` on a candidate | `{"ok":true,…,"to_status":"REJECTED"}`, candidate count 21,663 → 21,662 |

The production graph therefore still has **0 approved relations on purpose**.
Approval is a human provenance judgement; the tooling makes it possible and
auditable, and does not make it automatic. Bulk approval by script would be the
same rubber stamp as auto-approving during projection, which the projection
explicitly refuses to do.
