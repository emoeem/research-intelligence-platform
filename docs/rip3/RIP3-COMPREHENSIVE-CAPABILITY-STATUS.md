# RIP 3.0 Comprehensive Capability Status

Date: 2026-12-01
Baseline: `d402c7641b0e393256a6ed4e1ffbf6636d8e659e`

## P0 - Baseline and architecture convergence

Status: DONE

- Git, branch, HEAD and worktree verified.
- Current architecture and crate inventory documented.
- SQLite evidence/tool/skill schema baseline audited.
- Tool manifests and legacy registry surfaces identified.
- Production data was not modified.
- Architecture documents are under `docs/architecture-3.0/`.

## P1 - Research Engine

Status: PARTIAL

Implemented:

- Planner now creates dynamic pipelines based on research goal keywords and
  tool/verification requirements.
- Source Discovery scans real Tool Manifests, rulepacks and RTIS data directories
  and preserves caller resource hints.
- Evidence Extraction opens `RP_AUX_DB` or `migrations/platform.db` read-only,
  loads real Evidence rows and hashes `file://` content. Missing Evidence and
  unavailable storage now return execution failures instead of fabricated values.
- Targeted Research Engine tests pass: 17/17.
- Planner, Source Discovery, Evidence Extraction, Verification, Synthesis and
  Citation now contain real data-bound behavior or explicit data failure.

Remaining real behavior:

- Verification validates Evidence existence, governance, lifecycle,
  hash/payload availability and source-count policy. Full semantic contradiction
  and source-to-claim comparison remain future work.
- Synthesis uses real Evidence rows and payload/hash data, but natural-language
  thematic clustering and contradiction analysis require further implementation.
- Citation verifies Evidence existence in SQLite and emits only real anchors.
- Evaluator now scores completeness, Evidence coverage, citation-anchor integrity,
  provenance coverage, metadata consistency and freshness from the read-only
  SQLite data plane. Freshness requires an explicit evaluation time and age
  window; missing/invalid capture times do not qualify. Citation integrity only
  checks membership in the submitted Evidence set and existence, not report-text
  alignment. Only existing rows receive provenance anchors. Subject ID shape no
  longer fabricates quality scores.
- Evaluator still does not assess semantic Accuracy or Source Quality.
  Reproducibility now has a versioned ResearchRunManifest, deterministic
  manifest SHA-256, missing-field assessment and separate audit/replay/result
  states. **Automatic capture from PostgreSQL, content-addressed durable
  persistence (`research_run_manifests`, V0023), replay planning and
  append-only replay recording (`research_run_replays`) are now implemented and
  exercised against the production graph database via the `rp-manifest` CLI**;
  `rp-manifest evaluate` loads a sealed manifest instead of trusting a caller
  supplied blob. Replay *execution* (re-invoking tools and re-running the
  pipeline) is still absent and is not claimed: plans always report
  `NOT_EXECUTED`, and the first production manifest is recorded as
  `NOT_REPLAYABLE` because twelve pinning fields are not written by the research
  data plane today. Overall verdict remains INCOMPLETE while Accuracy or Source
  Quality is unassessed. See
  `final-acceptance/EVALUATOR-REPRODUCIBILITY-REPORT.md`.

These capabilities preserve their contracts but remain explicitly marked for
continued implementation; they are not reported as Done.

## P2 - Tool ecosystem

Status: PARTIAL

- Native Tool Registry and 56 native JSON/YAML manifests exist. Tool execution,
  health, trace and runtime capabilities exist.
- Trivy and Semgrep remain the only narrow host capabilities approved for the
  current native adapter. Trivy is fixed to staged local configuration scans;
  Semgrep is fixed to one staged Python file and the pinned local eval rule.
  Neither capability is a general vulnerability or source-code approval.
- A read-only host identity audit now records executable path, runtime version,
  SHA-256, package owner/license and package-integrity checks for 13 requested
  tool capabilities. See
  `P2-HOST-TOOL-IDENTITY-AUDIT-2026-12-01.md`.
- Important correction: `/usr/bin/httpx` is Encode's Python HTTPX CLI
  (`python-httpx`), not ProjectDiscovery httpx. ProjectDiscovery httpx is not
  installed and must not be registered against this executable.
- `pacman -Qkk` reported zero modified files for the 12 pacman packages checked.
  Semgrep's entrypoint digest is recorded separately; its existing full uv/Python
  tree and rule digests remain the runtime guard.
- Other host tools remain unregistered pending fixed argv, typed schemas, explicit
  target authorization, rate/concurrency controls, real egress enforcement,
  timeout/cancellation and Evidence mapping. No arbitrary-target scanning or
  automated exploitation was enabled.
- The native adapter's `network:none` metadata is not an OS network namespace.
  Host-first remains the default; Podman is used only where isolation or
  dependency conflict is required.

## P3 - Knowledge expansion

Status: PARTIAL

Read-only local recount remains: `migrations/platform.db` Knowledge 46, Evidence
700, Tool 20, Skill 125 and Research Task 42. Historical scale numbers are not
current production facts.

- SecLists, OSV, Atomic Red Team, Sigma and HackTricks review decisions remain
  in `RIP3-SOURCE-LICENSE-REVIEW-2026-12-01.md`. No unapproved corpus was copied
  into the production knowledge store. HackTricks remains HOLD; Sigma needs
  complete per-item attribution; OSV needs producer/dataset-level rights review.
- MITRE ATT&CK Enterprise v20.1 now has an exact upstream license review. The
  pinned commit is `f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7`; the pinned
  `LICENSE.txt` SHA-256 is
  `738144f7fb054722a4ef9d3367c51710341dc12fc574c6ac3a41daaaecd8bf5e`.
  MITRE explicitly grants research, development and commercial use subject to
  reproducing its copyright designation and license. The chosen scope is
  `metadata_only` with the exact required MITRE notice.
- A matching APPROVED source-rights record and real ingestion were exercised in
  an ephemeral isolated acceptance database only. No `platform*.db`, RTIS
  database or production runtime state was changed. Production rights approval
  and ingestion remain gated until the designated governance process records
  the same evidence against the production source snapshot.
- Per-item provenance, approved ingestion and parser/approval conformance for
  the remaining sources are still required; P3 remains partial.

## P4 - Knowledge graph and skill integration

Status: PARTIAL

- PostgreSQL V0011/V0012/V0013 provide cross-authority entity references,
  evidence-backed relations, source assessments and first-class Skill identity.
- OASIS `stix2` 3.0.2 remains locked in the project Python worker environment.
  The existing `rip.knowledge.stix.decode` ToolRun decoder validates STIX 2.1,
  enforces source path/size and commit pin, verifies byte count and SHA-256, and
  projects active ATT&CK techniques with metadata-only body stripping.
- Real ATT&CK v20.1 reconciliation is complete for the pinned snapshot. The
  local 55,277,605-byte `enterprise-attack.json` is byte-for-byte identical to
  the pinned upstream file (SHA-256
  `539a843a7b53ed9749740b2123dddae3726b1a4831841c32aca740b011b910b5`).
  STIX2 validation and the real RIP ToolRun path produced 706 active catalog
  entries: 227 base techniques + 479 sub-techniques. Raw attack-pattern count
  was 867, with 149 revoked and 12 deprecated; active IDs had zero missing,
  invalid or duplicate ATT&CK external IDs. Details:
  `P4-ATTACK-COUNT-RECONCILIATION-2026-12-01.md`.
- PostgreSQL graph tests were run against disposable PG17 databases:
  `unified_knowledge_relations` 4/4 passed, including typed Campaign and
  Detection Strategy relationships, candidate-only relation creation, current
  Evidence requirements before approval, source snapshot immutability,
  directionality and idempotency. The plugin-orchestrator STIX ToolRun suite
  passed 6/6, including the real pinned ATT&CK projection.
- Generic STIX 2.1 Import/Export has a separate offline Tool Manifest and real
  ToolRun path (`rip.knowledge.stix.interop`). It validates and preserves STIX
  objects, relationships, markings, external references and custom fields, and
  passes import → export → import round-trip tests.
- Pinned ATT&CK graph projection is implemented through the existing
  rights-checked `rip.knowledge.stix.decode` ToolRun. Decoder Manifest 0.1.2
  adds a strict metadata-only `graph_objects` allowlist for Campaign and
  Detection Strategy as well as the original ATT&CK entity types; descriptions,
  indicator patterns and executable content remain excluded. Projection requires
  the exact APPROVED `metadata_only` rights record, pinned commit and attribution.
- PostgreSQL V0020/V0022 provide typed AttackPattern, Campaign, CourseOfAction,
  DetectionStrategy, Malware, SecurityTool and ThreatActor identities; V0021
  adds USES and SUBTECHNIQUE_OF. Direction-sensitive `mitigates` and
  `revoked-by` mappings preserve RIP semantics. All projected relations remain
  CANDIDATE and every relation has hashed Evidence provenance.
- Real isolated ATT&CK v20.1 projection produced 2,767 typed non-Evidence
  entities and 21,663 Evidence-backed candidate relations: 706 DETECTS,
  1,477 MITIGATED_BY, 26 REFERENCES, 479 SUBTECHNIQUE_OF, 18,419 USES and
  556 USES_TOOL. There are zero unresolved active endpoints, zero unsupported
  active relationships, 159 explicitly skipped inactive-endpoint relationships
  and zero approved relations. Repeated projection is idempotent. Full counts
  and limits are in `final-acceptance/P4-RELATION-MAPPING-REPORT.md`.
- `rp-graph project --db <runtime DB>` exposes the gated projection command.
  Missing `RP_PG_DSN` and missing/insufficient source rights are both denied
  before graph projection. (Corrected 2026-12-01: the previously documented
  `rp-plugin ... stix-project --confirm` subcommand never existed.)
- `rp-graph rights-set` records the reviewed rights decision and
  `rp-graph-review approve-source|approve-relation|reject-*` performs the
  audited candidate→approved review that projection deliberately never does.
- Evidence-backed ATT&CK relationship candidate ingestion is now verified
  for the pinned v20.1 package. Full Skill/Workflow/Evidence graph population
  remains incomplete. Skill graph identity also includes Workflow and
  VerificationRule target types (PostgreSQL V0019); candidate Skill→Tool,
  Skill→Vulnerability, Skill→Workflow and Skill→VerificationRule edges retain
  Evidence and remain unapproved until explicit review.
- P4 remains PARTIAL until general STIX Bundle → RIP typed graph projection,
  broader CWE/CAPEC/Nuclei/PoC/Sigma/Atomic mappings, approved RIP graph export
  and API/browser governance workflows are complete. The pinned ATT&CK active
  relationship endpoint reconciliation is now zero unresolved/unsupported. See
  `final-acceptance/P4-RELATION-MAPPING-REPORT.md` and
  `final-acceptance/P4-STIX-INTEROPERABILITY-REPORT.md`.

## P5 - Retrieval quality

Status: PARTIAL

The existing mixed retrieval stack remains. A bounded human qrel review page
and isolated development store now accept explicit 0-3 judgments, preserve
annotator/revision/time/source hash, reject AI labels and the waived M4 batch,
and withhold metrics until every gradeable task is judged. The existing
301-row task file exceeds the 50-result cap and was not imported. A separately
approved small snapshot and authenticated reviewer configuration are needed
only for this optional human-ground-truth workflow; automated evaluation does
not require reviewer API keys. AI assessments must retain AI-assisted
provenance and cannot be presented as human truth. No human judgments or
metrics exist yet. The automated evaluator was run on the existing 301-row
AI-assisted snapshot: MRR 0.9286, nDCG@10 0.9287, Recall@5 0.8017 and
Recall@10 1.0; its result explicitly sets `human_ground_truth_claim=false`.
These characterization metrics do not complete Accuracy or establish a
golden corpus. A read-only API and Research page expose the AI-assisted
snapshot metrics with its digest and non-ground-truth label; live ranking
evaluation, a measured golden corpus and production quality gates remain
incomplete.

## P6 - Web and production

Status: PARTIAL

- Added a reproducible isolated live acceptance harness:
  `apps/server/selftest_rip3_p6_e2e.sh`, with Playwright tests in
  `web/qa/rip3/live.spec.ts` and config `web/playwright.rip3.config.ts`.
- The harness copies the local SQLite baseline into a mode-0700 temporary
  directory, starts `rp_server.py` with a temporary token and Vite API proxy,
  checks auth and 24 API read/validation surfaces, opens 11 core browser routes,
  and removes the server, token, DB copies, audit log and screenshot artifacts.
  It does not write production databases or the QREL review sidecar.
- Latest live result: 14/14 Playwright tests passed (7 API + 7 browser).
  Repeated API audits recorded 223-226 requests; the HTTP 200/499 split varies
  with browser route cancellations. All 499 responses were GET cancellations.
  Stable expected responses: four HTTP 201, two HTTP 401, five HTTP 400 and one
  HTTP 503 only on POST /api/qrel-review/batches. Zero non-GET aborts and zero
  unexpected 5xx; the harness fails on any other 5xx/503.
- Added axe-core WCAG 2.0/2.1/2.2 A/AA and best-practice audits on the home,
  QREL Review, Knowledge and Tools routes; no serious or critical violations.
- The run exposed and fixed a real 502 on `/api/plugins/trust-policy`: the
  server's default `rp-plugin` Cargo invocation still targeted the old
  `plugin-runtime` crate. It now invokes `plugin-orchestrator`; a regression
  test locks that default. The API route now returns 200 in the live browser run.
- Python server unittest discovery (apps/server): 58/58 passed; Tool Evidence detail unit tests: 3/3 passed; Python Worker suite: 252/252 passed.
  Web typecheck passed, Vitest 23 files / 160 tests passed, and production Vite
  build passed.
- Rust Workspace regression: 1,525 passed, 0 failed, 6 ignored. The
  baseline-sensitive worker-directory guard passed using explicit SHA-256 pins
  for the three pre-existing dirty worker files; no Git index changes were made.
- Clippy passed for the eight affected Rust packages with all targets and
  `-D warnings`. Targeted rustfmt checks passed for the newly edited worker guard
  and backup/restore test. Workspace-wide `cargo fmt --all -- --check` still
  reports formatting drift in other already-dirty files; those unrelated sections
  were left untouched rather than reformatting the user's existing work.
- Added authenticated draft verification-plan creation to the API and
  Research Plans UI; the rp-verify child receives the same RP_DB_PATH and
  RP_REPO_ROOT as the server.
- Added authenticated POST /api/tool-runs and a Tool Detail JSON input/run
  panel. Server policy permits only repo-owned T0, network:none, no-secrets
  python_worker tools with ACTIVE + VALIDATED/ENABLED catalog state.
  The endpoint delegates to rp-tool → rp-mcp → Tool Engine and writes only to
  the independent ToolRun/AUX DB; it does not create a second dispatcher.
  Mapped API caller identity is forwarded securely to rp-mcp and persisted to
  tool_run.caller_id via Engine.submit_for_caller.
- API and browser tests cover a real read-only T0 keyword ToolRun from Tool
  Detail, Evidence detail page/hash/source/run verification, Run detail lookup,
  and the Workflow Studio ToolRun path. Network-capable and higher-tier tools
  remain denied by this generic UI entry point.
- Unified /api/research/evidence/{id} detail now routes re-* to rp-verify and
  ev-* to the read-only main/aux Evidence store. The UI exposes SHA-256,
  storage_ref, source_pk, captured_by, trace_id and related Run. Full payload
  retrieval from external Storage Ref remains open.
- Fixed /api/runs to search main and aux ToolRun stores and merge list results
  with main-first duplicate resolution. This closes the case where the main
  database has an empty tool_run table while the actual ToolRun is in AUX_DB.
- This is still not full workflow acceptance. Research task execution,
  Evidence/graph mutation, broader Skill invocation, STIX graph flows and
  interrupted-process recovery still need dedicated isolated end-to-end
  scenarios before P6 can be marked DONE. The ToolRun path is currently proven
  with one read-only T0 knowledge-search capability, not the full tool catalog. Reports:
  `final-acceptance/P6-API-E2E-REPORT.md`,
  `final-acceptance/P6-BROWSER-E2E-REPORT.md` and
  `final-acceptance/P6-TOOLRUN-UI-REPORT.md`.
