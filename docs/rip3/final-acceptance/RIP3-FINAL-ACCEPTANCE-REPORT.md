# RIP 3.0 Final Acceptance Report

Date: 2026-12-01  
Overall status: **NOT PRODUCTION READY — P2/P3/P4/Evaluator/P6 remain partially complete**

## Completed in this continuation

### P4 — pinned ATT&CK typed graph projection

- STIX decoder Manifest upgraded to 0.1.2; metadata-only allowlist now includes Campaign and Detection Strategy in addition to the previous entity types.
- PostgreSQL V0022 adds first-class campaign and detection_strategy identities.
- The pinned ATT&CK v20.1 package was projected through the real rights-checked ToolRun path into a disposable PostgreSQL 17 database.
- Projection produced 2,767 typed non-Evidence entities, 21,663 candidate relations and 21,663 Evidence links.
- Relation coverage: 706 DETECTS, 1,477 MITIGATED_BY, 26 REFERENCES, 479 SUBTECHNIQUE_OF, 18,419 USES and 556 USES_TOOL.
- Zero unresolved active endpoints, zero unsupported active relationships, 159 relationships skipped due to inactive endpoints and zero approved relations.
- A second projection is idempotent; all relations remain CANDIDATE.
- Generic STIX 2.1 format Import/Export remains separate and continues to pass ToolRun round-trip validation.

### Evaluator — reproducibility foundation

- Added versioned ResearchRunManifest schema v1 with task, plan, planner, prompt, model, tool, runtime, retrieval, knowledge snapshot, source/Evidence, workflow, trace, environment and final-report identity fields.
- Added canonical manifest SHA-256 and distinct Audit Reconstruction, Execution Replay and Result Comparison states.
- Added host/container/mixed execution mode so host-native runs do not require a container image digest.
- Integrated optional manifest assessment into Evaluator request/result contracts.
- Missing manifest data keeps Reproducibility unassessed; Accuracy and Source Quality remain unassessed and prevent PASS.
- This is a metadata/assessment foundation, not automatic run capture, durable persistence or a replay execution system.

### P6 — API/browser business-flow slice

- Added authenticated POST /api/research/plans and a Research Plans UI draft-creation form.
- Fixed rp-verify subprocess environment propagation so CLI plan creation and reads use the same isolated RP_DB_PATH as the API server.
- Added a live API workflow scenario: create definition → run → human approval pause → explicit resume → succeeded → trace lookup.
- Added authenticated POST /api/tool-runs and Tool Detail UI execution through the existing rp-tool → rp-mcp → Tool Engine path. Browser dispatch is limited to repo-owned T0, network:none, no-secrets local tools with ACTIVE + VALIDATED/ENABLED catalog state.
- ToolRun API persists only into the configured independent ToolRun/AUX database; main catalog DB remains separate. Mapped caller_id is propagated through rp-mcp and persisted via Tool Engine.submit_for_caller.
- Unified Evidence detail supports re-* research evidence and ev-* Tool Engine evidence. Tool Evidence detail exposes SHA-256, storage_ref, source_pk, captured_by, trace_id and related Run; the browser verifies the Evidence detail route and hash. Storage Ref payload retrieval is now implemented as well (`GET /api/research/evidence/<id>/payload`, `ev-*` only, resolved inside the artifacts root with traversal and symlink refusal, capped at 4 MiB), and the served bytes are hashed and compared against the recorded `content_hash` before the body is returned — a mismatch is a 500 `evidence_payload_integrity_mismatch` whose error body carries no bytes.
- Expanded isolated Playwright acceptance from 14 tests to **35**, covering the ToolRun lifecycle, Evidence payload, graph read/review, the feedback→card review loop, the Skill catalogue and its dependency graph, approved-graph STIX export, and verification-plan dispatch plus the paused-state affordance.
- Repeated API audits: 223–226 requests; 4 × 201, 2 × 401, 5 × 400, one expected 503; 58–59 HTTP 499 GET cancellations per run; zero unexpected 5xx or non-GET client aborts.
- The workflow and ToolRun scenarios are local/read-only; no network scanner or arbitrary host command was executed.

## Verification

- STIX decoder + interop Worker tests: 15/15 passed.
- Full Python server test suite: 58/58 passed.
- Full Python Worker suite: 252/252 passed.
- tool-registry and mcp-server Rust test suites: passed after caller-token propagation and caller-attributed ToolRun submission.
- Research Engine tests: 25/25 passed.
- intel-db unified knowledge relation tests against disposable PG17: 4/4 passed.
- plugin-orchestrator STIX ToolRun tests: 6/6 passed.
- cargo check --offline --workspace: passed.
- cargo clippy --offline --workspace --all-targets -- -D warnings: passed.
- Web typecheck: passed.
- Vitest: 23 files / 160 tests passed.
- Vite production build: passed.
- Isolated live Playwright/API acceptance: 14/14 passed, zero unexpected 5xx/client aborts.

## Remaining release blockers

1. **P2 — Tool ecosystem:** network-capable tools still need per-tool accepted argv, scope, egress enforcement, budgets, cancellation, Evidence mapping and denial tests. Existing Trivy/Semgrep capabilities remain narrow.
2. **P3 — Source rights:** SecLists, OSV, Sigma, Atomic Red Team, HackTricks and Nuclei templates retain item/dataset-level rights and attribution gates. No blanket ingestion is authorized.
3. **P4 — Graph interoperability:** general STIX Bundle → RIP typed graph import, broader CWE/CAPEC/Nuclei/PoC/Sigma/Atomic mappings, approved RIP graph export and API/browser graph governance remain.
4. **Evaluator:** Accuracy requires independent claim/evidence Ground Truth; Source Quality needs explicit, explainable assessment. Reproducibility now has automatic capture, durable content-addressed manifest storage (V0023), **append-only execution-time pinning (V0024, `research_run_pins`)**, replay planning, append-only replay recording and digest-level output diffing — see `EVALUATOR-REPRODUCIBILITY-REPORT.md`. The twelve pinning fields that previously could never be filled are now recorded at execution time by `agent-engine` (`ExecutionPins`) and merged with pin-over-argument precedence; `capture` on a pinned run reports `missing_fields: []` and a replayable plan. Replay **execution** remains unimplemented and is not claimed. What remains open on this axis is only that: a replayable plan is not a replay.
5. **P6 — Full lifecycle:** local T0 ToolRun creation, **status, cancellation and Evidence payload retrieval** are accepted end to end through the same governed `rp-tool → rp-mcp → Tool Engine` channel (GET `/api/tool-runs/<id>`, POST `/api/tool-runs/<id>/cancel`, GET `/api/research/evidence/<id>/payload`, all bound to isolation-checked resolvers), and the projected knowledge graph is now **readable and reviewable** through the API (`GET /api/graph` aggregates with per-source narrowing; `POST /api/graph/{sources,relations}/<id>/{approve,reject,quarantine}` reaching the same two-stage engine path as the CLI, with reviewer+reason mandatory and every engine refusal surfaced verbatim). The knowledge feedback loop is also closed through the API: report ingestion produces `kfc-*` candidates, and `GET /api/feedback-candidates[/<id>]` plus `POST …/{promote,reject}` make them reviewable — promotion mints a `CANDIDATE` card and is verified *not* to publish; the card then has its own review face (`GET /api/knowledge-cards[/<id>]`, `POST …/{approve,reject,quarantine,deprecate}`) whose quality-score gate was observed firing (422 "quality score not computed yet" → score 0.54 → 200 `APPROVED`). Caller attribution on the REST channel is now real end to end (`tool_run.caller_id` = the validating key's caller, verified by direct DB read), so a run created through the API is attributable rather than anonymous. Since this paragraph was first written the lifecycle has filled in further: verification plans can now be **dispatched over HTTP** (`POST /api/research/plans/<id>/execute`, accepted-not-completed) and interrupted mid-flight — `pause`/`resume`/`cancel` were driven against 600-item plans on both the CLI and the API, with the in-flight item finishing and the rest left `result_status: null` rather than mass-labelled; the approved graph exports to STIX 2.1 with a stable semantic digest; and the Skill catalogue plus its 146 `USES_TOOL` candidate edges are visible through CLI, API and UI. The report ledger is now readable too (`GET /api/research/reports[\/<id>]`, `/api/research/report-tasks`, `/research/reports`): 12 reports across 7 tasks had been stored since the reports migration with no read face at all. Still open: interrupting a genuinely *running* **ToolRun** (the plan-level check works, but no T0 tool can be caught mid-flight for the run itself), task→report research execution, skill *invocation* (catalogue/detail/body/dependency now exist), retry of a failed provider call, and publication — note that `review_status` has no `PUBLISHED` value by design: `APPROVED` is what enters retrieval, so "publishing a CANDIDATE card" was never a gap, only a mis-worded ask.
6. **Final release:** production rights/authorization sign-off, production snapshot data-integrity review and final diff review remain.

## Safety and worktree discipline

- P4 graph projection and the P5 manifest capture/seal/evaluate/record run were
  performed against the configured production graph database (`rip_platform` on
  127.0.0.1:55432) after taking a `pg_dump -Fc` backup; the historical statement
  below about disposable databases applied to earlier batches only.
- **Incident (2026-12-01, recorded after the fact):** while running the full
  workspace test suite, `RP_TEST_PG_DSN` was pointed at the production database.
  Integration tests write to whatever database that variable names, so
  `donor_governance`, `phase7_maintenance` and `stix_toolrun` mutated production:
  entities 24,752→24,791, relations 21,987→21,999, plus 14 feedback candidates,
  14 ingestions, 12 extra reports and 5 pin rows created by tests. Recovery used
  the pre-V0024 dump to drop and recreate `rip_platform`, then re-applied V0024;
  verified back to `entity 24752 / relations 21987 / reports 12 / feedback 7 /
  ingestions 7 / pins 0`. The contaminated state was dumped first and retained.
  A follow-up error — writing a pin for the non-existent run `run-p5-prod-001`
  with a fabricated model identity — was removed by the same restore, leaving
  **zero** production pins, which is the honest state: no real run has been
  pinned yet. Root cause was the absence of any guard between tests and real
  data; the fix is `scripts/pg-test-isolated.sh`, which refuses protected
  database names and gives each test target its own throwaway database. That
  runner immediately exposed two latent isolation bugs in the tests themselves
  (a shared workspace constant in `donor_governance`, and a table-wide injected
  trigger in `phase7_maintenance`), both now scoped correctly.
- Destructive schema experiments (V0023 rehearsal, graph review drills) ran on
  disposable clones created with `CREATE DATABASE … TEMPLATE …` and dropped after.
- The live API/browser harness used private temporary SQLite copies and a temporary API token.
- No external target scan, exploitation, bulk source ingestion, Git commit or push was performed.
- **Correction (2026-12-01, recorded after the fact):** this line previously
  stated that existing uncommitted user work was preserved. That is no longer
  accurate. During a formatting-gate attempt, `cargo fmt --all` was followed by
  `git checkout -- crates/`, which reverted uncommitted work in `crates/` that
  was not recoverable: the files were never added to the git object database, so
  no dangling blob contains them (`git fsck` produced 595 dangling blobs, none
  matching). Lost work spanned plugin-orchestrator, plugin-runtime STIX ingestion,
  agent-engine, audit-engine, context-broker, database migrations tests,
  domain kcard and intel-db. The affected code was subsequently rewritten from
  scratch against the surviving tests and call sites. **Standing rule: never run
  `git checkout`/`reset`/`clean`/`stash` against a directory containing
  uncommitted work; format only individual files with `rustfmt --edition 2021`.**
- No claim of Production Ready is made.

## Decision

Do not label RIP 3.0 Production Ready. This continuation closes the pinned ATT&CK
typed relationship projection slice against the production graph database, adds the
governed graph review entry point, and closes the Evaluator reproducibility
capture/persistence/replay-recording gap that previously made "reproducible" an
assertion about a document existing only in an HTTP body. Legal rights for P3 sources,
semantic Accuracy / Source Quality assessment, replay *execution*, broader graph
interoperability (including approved-state STIX export and browser governance) and
complete business-flow acceptance remain release blockers.

Verification for this revision: workspace `cargo test` **1562 passed / 0 failed /
6 ignored**; `cargo clippy --workspace --all-targets -D warnings` clean;
`cargo fmt --all --check` clean; PG integration targets run through
`scripts/pg-test-isolated.sh` — **15/15 pass**, each against its own database;
Python server suite **198/198**; exercised live against disposable database
copies — ToolRun create 201 / status 200 with artifact+evidence+trace / cancel on
a terminal run 200 `accepted:false` / 401/400/404 negatives; Evidence payload
200 with a SHA-256 recomputed from the bytes matching the recorded digest;
`/api/graph` 200 against the real production graph (24,752 entities, 21,985
relations) including per-source narrowing; graph review writes exercised on a
`TEMPLATE rip_platform` clone — the pre-source approval was refused 422 with the
engine's own reason, then source approval → relation approval 200 with the
review log recording `CANDIDATE → APPROVED` by `user:emo`, production re-checked
unchanged (21,985 CANDIDATE / 2 REJECTED); the approved-graph STIX export was
exercised on a clone (three objects round-tripped through a real STIX 2.1 bundle
with the original relationship id and direction preserved, and a stable semantic
digest across two calls); and the verification-plan dispatch hop was exercised
live — `POST /api/research/plans/<id>/execute` accepted a ready plan, the child
`rp-verify execute-plan` wrote both Evidence frames, and the item settled to
`NOT_TESTED` because the pinned nuclei image is not present locally (the pin
working as intended, not a passing scan). Full rip3 Playwright suite **40/40**
against the isolated API+Vite pair, including the ToolRun caller-attribution
assertion that used to fail because `RP_TOOL_CALLER_TOKEN` had no consumer in the
Rust dispatch chain and `run_tool` never called `submit_for_caller`, the Skill
catalogue spec (list / comma-boundary role filter / body read with hash and size
/ traversal rejection / axe), the skill→tool dependency panel, and the plan
execution dispatch spec (draft refused 409 / empty template / missing `author:` /
ready plan dispatched from the page with an acceptance-not-result note / axe).
