# P6 API End-to-End Report

Date: 2026-12-01  
Status: **PARTIAL — plan creation/read, verification-plan execution dispatch, human-gated workflow execution/trace, the ToolRun create/status/cancel lifecycle with caller attribution, Evidence payload retrieval, the knowledge graph read *and* review-write faces, the knowledge feedback/card review loop, the Skill catalogue (list/detail/body), the Skill→tool dependency graph, and approved-graph STIX 2.1 export are verified on isolated data; task→report research execution, skill tool-chain invocation, and provider retry remain**

## Verified API workflows

### Research verification plan

- Added authenticated POST /api/research/plans.
- The endpoint validates title, task_ref, workspace_id, target_summary and optional budget before dispatching rp-verify plan-create.
- New plans are created as draft; this endpoint does not execute a scan or authorize an external target.
- Fixed _rp_verify_json so rp-verify receives the same RP_DB_PATH and RP_REPO_ROOT as the API server. Previously the CLI child could use its default database rather than the isolated API copy; plan creation and subsequent reads could diverge.
- Added a Research Plans UI form for draft creation, with stable task-reference validation and an explicit note that execution still requires target authorization and plan configuration.

#### T0 local ToolRun API

- Added authenticated POST /api/tool-runs.
- The API accepts a strict request shape, validates stable IDs and bounded JSON input, and checks the current Tool catalog state.
- Browser dispatch is restricted to repo-owned Manifest files with kind=tool, permission_level=T0, network.mode=none, no secrets and python_worker runtime; catalog state must be ACTIVE and VALIDATED/ENABLED.
- The API delegates to the existing rp-tool → rp-mcp → Tool Engine path. It does not add a second execution engine or write ToolRun rows directly.
- ToolRun state is written only to the configured independent RP_TOOL_RUN_DB/RP_AUX_DB. The main catalog DB remains the Tool Engine's separate read-only source.
- The live API test verified missing credentials → 401, valid local read-only keyword search → 201/SUCCEEDED with run_id and Evidence, GET /api/runs detail → same persisted run with caller_id=caller-rip3-p6-e2e, GET /api/research/evidence/ev-* → the same Evidence row with SHA-256/source_pk/run_id, and unknown request fields → 400.
- The route is deliberately not a general network-tool launcher. T1+ tools, network-capable tools, secret-bearing manifests and unapproved catalog states are rejected.

### ToolRun status and cancellation lifecycle

Before this batch the ToolRun API could only *create* a run: `rp-tool status`
and `rp-tool cancel` existed as CLI verbs but no route reached them, so a caller
that had a `run_id` had no supported way to observe or stop it. Three things
were added, all delegating to the existing governed path rather than adding a
second one.

- **GET `/api/tool-runs/<run_id>`** — reads one run through `rp-tool status` →
  `rp-mcp` → `rip.get_run_status`. The response carries status, timestamps,
  `trace_id`, `artifacts[]` and `evidence[]`, plus an `execution_policy` block
  naming the dispatch path.
- **POST `/api/tool-runs/<run_id>/cancel`** —Bearer-gated write that forwards to
  `rp-tool cancel` → `rip.cancel_run`. Cooperative cancel only accepts `RUNNING`
  and `WAITING_FOR_RUNNER`; every other state returns `accepted: false` with an
  explanatory note and **no invented terminal state**. The API does not
  transition the row itself.
- **`_tool_run_store()`** — one shared resolver for all three faces. It refuses
  an unconfigured store (503), a missing store file (503, and never creates it),
  and a store that resolves to `RP_DB_PATH` (403). A status read that silently
  fell back to the catalog database would report runs the create path is
  forbidden to write — the isolation rule has to bind reads too.

Two implementation details worth recording:

- The status/cancel child process gets its own budget (`RP_TOOL_RUN_STATUS_TIMEOUT_S`,
  default 45s), deliberately shorter than `TOOL_RUN_TIMEOUT_MAX_S` (180s). A
  status read is a handshake plus one `tools/call`; inheriting the tool budget
  would let an API worker hang three minutes on a read.
- `cancel` returns `{"ok": true, ...}` but `status` returns the **bare run
  record**, which has no `ok` key. The first implementation required
  `payload.get("ok") is True` and therefore rejected every successful status
  read with 422 while the mocked unit test passed — the mock had invented the
  envelope the code wanted. The gate is now "child exited 0 and did not say
  `ok: false`", and `test_status_accepts_the_bare_run_record_envelope` pins the
  real shapes of both faces.

Live verification against a disposable SQLite copy, a dedicated API process and
a temporary caller key (all deleted afterwards):

| Case | Result |
|---|---|
| POST create `rip.kb.keyword_search` | 201, `rn-a85ef645eba5195600000000`, SUCCEEDED |
| GET status | 200, same run, 1 artifact, 1 evidence, `trace_id` present |
| POST cancel on a SUCCEEDED run | 200, `accepted: false` + note, status untouched |
| GET status without a token | 401 |
| GET status with a malformed id | 400 `bad_run_id` |
| GET status for an unknown id | 404 `tool_run_not_found` |

Unit coverage: `apps/server/test_tool_run_status_cancel.py` — **15 tests**
(run-id validation before the store is touched, store isolation and
non-creation, budget ordering, delegation argv/env for both faces, both
envelopes, explicit `ok: false`, 404/502/504 mapping, route wiring). Full Python
server suite: **83/83 passed** (was 70).

### Evidence payload retrieval from the Storage Ref

An Evidence row carried a `content_hash` and a `storage_ref` but the API stopped
there: a reviewer could prove an artifact existed and still not read it. That is
the gap between "the run produced evidence" and "the evidence is inspectable",
and it was listed as an open P6 item.

**GET `/api/research/evidence/<ev-id>/payload`** now returns the artifact bytes
as base64 alongside the verified digest:

- **`storage_ref` is treated as untrusted**, even though the Tool Engine wrote
  it. It arrives through a database row and an id taken from the URL, so only
  paths resolving inside `RP_EVIDENCE_ARTIFACTS_DIR` are accepted; traversal,
  symlinks, opaque URIs and non-files are rejected before a byte is served.
  Absolute paths are accepted only when they resolve inside that configured
  root, matching the Tool Engine's file-backed Artifact mode.
- **The bytes are hashed before they are served.** A mismatch returns
  `500 evidence_payload_integrity_mismatch` and the body is never included in
  the error — serving unverified bytes under a recorded hash would make the hash
  decorative.
- **4 MiB single-response cap** (`413`), matching the WSW body-read precedent.
- Only `ev-*` ids are accepted; `re-*` (rp-verify evidence) has its own read
  face and returns `400`.
- The route is matched **before** the plain `/api/research/evidence/<id>` branch.
  That branch rejects any id containing a slash, so a `/payload` suffix would
  otherwise have silently fallen through to the detail handler.

Live verification against a disposable SQLite copy (deleted afterwards):

| Case | Result |
|---|---|
| ToolRun create → `ev-88e3fb8acbfc6789dd5f958b` | 201, SUCCEEDED |
| Evidence detail | 200, `storage_ref` = `rip-data/artifacts/<run>/art-*.json`, hash recorded |
| Evidence payload | 200, 587 bytes, SHA-256 recomputed from the bytes equals the recorded digest bit-for-bit |
| Payload without a token | 401 |
| Payload for an unknown `ev-` id | 404 |
| Payload for a `re-` id | 400 with the prefix explanation |

`apps/server/test_evidence_payload.py` — **14 tests**: path resolution, in-root
absolute acceptance, out-of-root rejection, two traversal shapes, symlink
rejection, opaque URI rejection, missing file, empty ref, hash-verified success,
hash-mismatch refusal (asserting the bytes are absent from the error), oversize,
non-`ev` ids, and the route ordering invariant. Full Python server suite:
**207/207 passed** in the current worktree.

### Knowledge graph read face

The ATT&CK projection put 24,752 entity refs and 21,985 relations into the
production graph database, and **none of it was reachable through the API**. The
only consumer was `rp-graph-review` on a terminal. A Web workbench showing a
knowledge area with no graph is reporting an empty system that is not empty.

**GET `/api/graph`** exposes the aggregates through `rp-graph-review stats`:

- Totals: `entity_total`, `graph_entities` (non-evidence), `evidence_entities`.
- `relations_by_status` and `relations_by_type` — every type the projection can
  emit is visible, so a reviewer can see that 706 DETECTS edges exist without
  paging 21,985 rows.
- `entities_by_type` and `sources_by_status` — the second is what tells an
  operator whether the approval chain has started at the source stage or not.
- `?source=` narrows every group to one provenance. **Both naming faces must be
  reachable from one value**: relations key on `relation_source`
  (`stix2.1:<plugin_id>:<version>`) while sources key on `source_system`
  (`<plugin_id>`). The first implementation matched only the source-system form
  and silently returned `entities_by_type: {}` and an empty source breakdown for
  a fully-populated filter — an empty result that looks exactly like "this source
  contributed nothing".

Production response (no filter):

| Group | Values |
|---|---|
| entity_total / graph / evidence | 24,752 / 3,014 / 21,738 |
| relations_by_status | CANDIDATE 21,985, REJECTED 2 |
| relations_by_type | USES 18,419, MITIGATED_BY 1,477, DETECTS 707, USES_TOOL 703, SUBTECHNIQUE_OF 479, REFERENCES 200, CONTRADICTS 1, SAME_CONTENT 1 |
| entities_by_type | malware 748, attack_pattern 706, detection_strategy 706, course_of_action 268, threat_actor 187, security_tool 114, detection_template 83, skill 73, campaign 57, vulnerability 45, knowledge_card 26, technical_document 1 |
| sources_by_status | UNREVIEWED 24,754, REJECTED 1 |

With `?source=stix2.1:knowledge.attack-stix:0.1.2` the same call narrows to the
ATT&CK contribution only: 706 attack_pattern, 748 malware, 706
detection_strategy, 268 course_of_action, 187 threat_actor, 95 security_tool, 57
campaign; relations 18,419/1,477/706/556/479/26; sources 24,430 UNREVIEWED. The
source breakdown is the load-bearing number: **0 APPROVED sources** means the
graph cannot legally advance until a human reviews provenance, which is exactly
what the two-stage contract intends.

The route is read-only by construction — it is registered in `API_ROUTES`, and a
test asserts `"/api/graph"` never appears in `do_POST`. Missing DSN is `503
graph_unconfigured` (not an empty graph), a missing CLI is `503
graph_cli_unavailable` with the expected path, CLI refusal surfaces its own code,
and the read budget (`RP_GRAPH_READ_TIMEOUT_S`, default 45s) is asserted shorter
than the write budget so a stuck aggregate cannot pin an API worker for two
minutes.

`apps/server/test_graph_api.py` — **11 tests**. Full Python server suite:
**108/108 passed** (was 97).

### Knowledge graph review write face

The read face made the graph visible; the decisions were still terminal-only.
`rp-graph-review approve-source` / `approve-relation` existed but no route
reached them, so a reviewer working in the Web workbench could see 21,985
candidate relations and change none of them.

Two write routes now reach the same two-stage engine path:

- **POST `/api/graph/sources/<kesrc-id>/{approve,reject,quarantine}`**
- **POST `/api/graph/relations/<krel-id>/{approve,reject}`**

What they refuse to do is the substance:

- **No anonymous decisions.** `reviewer` and `reason` are both required and
  never defaulted. The audit trail is the PostgreSQL review log, so a row
  attributed to nobody would be worse than no row at all.
- **No fabricated assessment values.** `approve-source` requires `trust_class`
  and `license_status`. On the reject path the server initially omitted
  `--license-status` and let the CLI reuse whatever was stored — but the CLI
  overwrites the assessment with what it is given, so a default `UNKNOWN` would
  have silently rewritten a previously *verified* license to unknown. Both verbs
  now require the caller to state it.
- **No rubber-stamp approvals.** An approval with no confidence value, or with
  no current, hashed, URI-backed Evidence source whose own assessment is
  APPROVED, is refused by the engine. That refusal is surfaced verbatim as
  `422` with its original message rather than being flattened into a generic
  failure — the caller needs to learn *which* prerequisite is missing.

Live verification against a `TEMPLATE rip_platform` clone (dropped afterwards;
production re-checked as unchanged):

| Case | Result |
|---|---|
| approve-relation **before** source approval | 422 `review_failed`: "relation approval requires at least one current, hashed Evidence source" |
| approve-source with `OFFICIAL_PRIMARY` / `MITRE-ATTACK-License` / `VERIFIED` | 200, `APPROVED` |
| approve-relation after the source cleared | 200, relation `APPROVED`, `confidence=0.5` |
| review log | `CANDIDATE → APPROVED`, reviewer `user:emo` |
| reject-relation on another candidate | 200, `REJECTED` |
| `/api/graph` afterwards | `APPROVED: 1, CANDIDATE: 21983, REJECTED: 3` |
| no token / no reviewer / unknown verb / malformed id | 401 / 400 `reviewer_required` / 404 / 400 |

The guard firing first is the important row: it proves the API cannot shortcut
the two-stage contract, because the same engine check that protects the CLI
protects the route.

`apps/server/test_graph_api.py` — **23 tests** (11 read + 12 write, including a
cross-language assertion that every `RELATION_TYPE` the server accepts appears
literally in the `V0019`/`V0021` migration constraint). Full Python server suite:
**120/120 passed** (was 108).

### Knowledge feedback loop: report ingestion to a knowledge card

The last unbridged segment of the lifecycle. `rp-ingest report` turns each
finding in a stored Report IR into a `PENDING_REVIEW` feedback candidate
(`kfc-*`), but **nothing served those candidates**: `rp-kc feedback-list` was
the only access path. In the browser, a research report could be ingested and
then the resulting candidate queue was invisible — the loop ended at the last
hop.

Four routes close it:

| Route | Purpose |
|---|---|
| `GET /api/feedback-candidates` | queue, `?workspace_id=`, `?status=`, `?limit=` |
| `GET /api/feedback-candidates/<kfc-id>` | snapshot, evidence refs, provenance |
| `POST /api/feedback-candidates/<kfc-id>/promote` | mint a `CANDIDATE` knowledge card |
| `POST /api/feedback-candidates/<kfc-id>/reject` | close without minting |

Behaviours worth naming:

- **Promotion mints, it does not publish.** The card lands as
  `review_status=CANDIDATE`, `verification_status=UNVERIFIED`; the post-check
  `count(*) where review_status='PUBLISHED'` is **0**. A review promotion is not
  a publication, and the API does not pretend otherwise.
- **Decisions are attributable.** `reviewer` and `reason` are mandatory and
  never defaulted; the row records `reviewer=user:emo` alongside the new
  `knowledge_id`.
- **Status is a closed vocabulary** (`PENDING_REVIEW/PROMOTED/REJECTED/MERGED`)
  rather than a pass-through query string.

One defect surfaced only against the real binary: `rp-kc` writes its error
envelope to **stdout** as `{"error": {"code": "...", "message": "..."}}`, and the
first implementation did `str(parsed["error"])`, so the API leaked the Python
dict repr —

```
"message": "{'code': 'invalid', 'message': 'feedback candidate not found: kfc-…'}"
```

— and a bogus `kfc-` id also produced `404` from a *string substring match* on
that repr rather than from the code. Unwrapping the inner `code`/`message` fixed
both: the unknown-candidate body is now `"feedback candidate not found: kfc-…"`,
and the mapping is `not_found`/`unknown_candidate` → 404, anything else → 422
with the CLI's own code.

Live end-to-end on a database clone (dropped afterwards; production re-checked
unchanged at 20 cards):

| Step | Result |
|---|---|
| ingest `rep-18ec9079319d68340023` | `REVIEW_PENDING`, 1 candidate, 1 evidence ref |
| `GET /api/feedback-candidates?workspace_id=…&status=PENDING_REVIEW` | 200, count 2 |
| `GET /api/feedback-candidates/kfc-…0001` | 200, snapshot + 1 evidence ref + provenance |
| `POST …/promote` | 200, `knowledge_id=kc-18ed210f59da647b0000`, `CANDIDATE` |
| database | `PROMOTED`, `reviewer=user:emo`, card `CANDIDATE`/`UNVERIFIED` |
| `POST …/reject` on the second | 200, `REJECTED` |
| no token / no reviewer / unknown verb / bad id / unknown id | 401 / 400 / 404 / 400 / 404 |

`apps/server/test_graph_api.py` — **34 tests** (11 graph read, 12 graph write, 11
feedback). Full Python server suite: **131/131 passed** (was 120).

### Knowledge card review face

Promotion mints a `CANDIDATE` card; the card itself still needed an approval
path. `rp-kc review` was the only way to move one into research context, so the
API closed at a card that no route could advance.

- **GET `/api/knowledge-cards`** — the review queue, `?status=` over the real
  `ReviewStatus` vocabulary (`DISCOVERED/PARSED/CANDIDATE/APPROVED/QUARANTINED/
  REJECTED/DEPRECATED`), with a computed `count`.
- **GET `/api/knowledge-cards/<kc-id>`** — full card: content, quality score,
  quality flags, verification status, evidence level.
- **POST `/api/knowledge-cards/<kc-id>/{approve,reject,quarantine,deprecate}`**.

The engine's two gates are observable through the route rather than being
flattened. Approving a card whose score has never been computed returns:

```json
{"error": {"code": "invalid",
           "message": "approve blocked: quality score not computed yet (rp-kc score first)"}}
```

That is a genuine workflow requirement, not a bug: quality scoring is a separate
step, and the API refuses to approve an unscored card instead of assuming a
score. After `rp-kc score` produced `0.54`, the same request returned 200 and the
row moved `CANDIDATE → APPROVED, quality_score=0.54`. Hard risk flags are the
other gate, and they take the same 422 path with their own message.

Live on a database clone (dropped; production re-checked at 20 cards, unchanged):

| Case | Result |
|---|---|
| list `?status=CANDIDATE` in `ws-ma3-donor` | 200, count 2 |
| detail | 200, `CANDIDATE`, `quality_score=null`, `flags=[]` |
| approve before scoring | 422 `invalid`: "quality score not computed yet" |
| approve after `rp-kc score` (0.54) | 200 `APPROVED`, row updated |
| reject the other card | 200 `REJECTED` |
| no token / bad id / unknown verb / no reason | 401 / 400 / 404 / 400 `reason_required` |

`apps/server/test_graph_api.py` — **43 tests**. Full Python server suite:
**140/140 passed** (was 131).

### REST ToolRun caller attribution

The `live.spec.ts` acceptance test asserts `detail.run.caller_id == "caller-rip3-p6-e2e"`
and `created.requested_by == "caller-rip3-p6-e2e"`. It failed with `null` until the
attribution chain was repaired; the breakage was structural, not a test bug.

- Before the fix, `rp_server.py` forwarded the already-validated bearer key to the
  `rp-tool` child as `RP_TOOL_CALLER_TOKEN` (see `_rp_tool_run_json`), but **no Rust
  code read that variable** — a repository-wide grep for `RP_TOOL_CALLER_TOKEN`
  returned nothing under `crates/`. `crates/tool-registry/src/bin/rp-tool.rs`
  instead minted its own `ephemeral_token()` and injected it as `RP_MCP_TOKEN`.
- `crates/mcp-server/src/bin/rp-mcp.rs` resolves the caller by hashing that token
  and joining against `api_key`/`caller`. A freshly minted random token can never
  match a stored key, so `collab_caller` was always `None`.
- `collab_caller` only fed the seven *collaboration* dispatch tools. The `run_tool`
  path called `engine.submit_correlated(&request, Some(&run_id))`, which has no
  caller parameter at all — `Engine::submit_for_caller` existed but was only used
  by `agent-engine`. So `tool_run.caller_id` was structurally always NULL for the
  REST channel.

Fix, in two places:

1. `rp-tool` honours `RP_TOOL_CALLER_TOKEN` when present, passing the host-validated
   key through as `RP_MCP_TOKEN`; it falls back to `ephemeral_token()` otherwise, so
   direct CLI invocation still works and honestly leaves `caller_id` NULL rather
   than inventing one.
2. `dispatch.rs` `run_tool` now calls
   `engine.submit_for_caller(&request, Some(&run_id), self.collab_caller.as_deref())`.
   When the caller is unknown this is byte-for-byte equivalent to
   `submit_correlated`, so the direct-invocation path is unchanged.

Verified live against the isolated API with a real bearer key:

| Step | Result |
|---|---|
| `POST /api/tool-runs` | 201, `requested_by=caller-rip3-p6-e2e` |
| `SELECT caller_id FROM tool_run` | `caller-rip3-p6-e2e` (previously NULL) |
| Full rip3 Playwright suite | **18 passed** (was 17 passed / 1 failed) |

Gates after the change: `cargo test --workspace` 1562 passed / 0 failed / 6 ignored,
`cargo clippy --workspace --all-targets -D warnings` clean, `cargo fmt --all --check`
clean, Python server suite 140/140, web `tsc --noEmit` and `vite build` clean.

## Human-gated workflow and trace

- Created a real workflow definition through POST /api/workflows.
- Started a run through POST /api/workflow-runs.
- Verified the run paused at the human approval node and exposed awaiting_approval.
- Resumed through the authenticated REST endpoint with an explicit approval payload.
- Verified terminal succeeded state, approval audit payload, completed end node and trace_id.
- Queried the trace API using the returned trace_id.
- The workflow contains no external scanner or network tool; this is a safe local approval/resume lifecycle test.

### Existing live read and governance surfaces

- Missing/invalid authorization and valid-token access.
- Research plan detail and list.
- Workflow definitions, WorkflowRun status and trace.
- Evaluator characterization remains separate from human ground truth.
- QREL review write path without a reviewer remains 503, as intended.
- Browser/API read surfaces for the existing workbench are still exercised by the same isolated harness.

## 2026-12-01 live acceptance run

Harness: apps/server/selftest_rip3_p6_e2e.sh  
Data: private temporary copies of SQLite databases, temporary API token, dedicated API process and Vite proxy.

- Playwright: **14/14 passed** (7 API acceptance tests + 7 browser acceptance tests).
- Repeated API audits: **223–226 requests**; the HTTP 200/499 split varies with browser GET cancellations.
- Stable status counts: 4 × 201, 2 × 401, 5 × 400, 1 expected × 503; all HTTP 499 responses were GET cancellations.
- Unexpected 5xx responses: **0**.
- Expected negative cases: missing credentials for overview and ToolRun → 401; malformed ToolRun fields and invalid plan title/missing query identifiers → 400; reviewer-less POST /api/qrel-review/batches → 503. HTTP 499 entries (58–59 per run) are browser navigation/client-abort GETs; the harness reported zero unexpected client aborts.
- The harness now fails if an unexpected 5xx appears. Its EXIT trap stops the API/Vite processes and deletes the temporary directory by default. RIP3_KEEP_E2E_TMP=1 is an explicit diagnostic-only override.

## Unit and browser-facing checks

- ToolRun API policy tests: 6/6 passed, including rejection when the ToolRun DB resolves to the main catalog DB. Tool Evidence detail tests: 3/3 passed (AUX preference, SHA-256/source/run provenance, missing/invalid IDs). Full Python server suite: 58/58 passed; full Python Worker suite: 252/252 passed. Research plan API helper tests: 4/4 passed, including CLI result validation and assertion that the child process uses the same isolated DB path.
- Python server syntax compilation: passed.
- Browser plan creation and authenticated plan detail are tested against the live API, not a frontend mock.

## Skill catalogue: 125 skills that had no read face at all

The Skill matrix row was the largest hole left in P6: 125 RTIS skills were on disk
(`rip-data/plugins/installed/knowledge.rtis-redteam/0.2.0/skills/`, 1,029,879 bytes
total, largest `android-security-audit.md` at 48,357 bytes) and in the `skill`
table (119 enabled), but neither the API nor the browser could read them. The
knowledge base had cards, the tool centre had a catalogue, runs had records —
skills had nothing.

| Method | Path | Behaviour |
| --- | --- | --- |
| GET | `/api/skills` | Catalogue with `q`/`role`/`governance`/`limit`; metadata only |
| GET | `/api/skills/<id>` | One skill row with its description and `when_to_use` |
| GET | `/api/skills/<id>/body` | Markdown body, plus `size_bytes` and `content_sha256` |

Design decisions that are load-bearing:

- **The body is a separate endpoint.** 125 bodies average ≈ 8 KiB; returning them
  inside the list would move ~1 MB per page load for a reader who opens one skill.
  The separate face also lets the response carry the hash the reader needs to know
  *which* body they got.
- **`roles` is comma-separated text, not JSON.** `migrations/001_init.sql:326`
  documents it as "逗号分隔角色（源为单维 role，M6 规范化）". Parsing it with
  `json.loads` yields `{"_raw": "recon"}` — the first implementation did exactly
  that and the API faithfully served a dict where a list belonged. The row shaper
  now splits on commas and drops blank fragments.
- **Role filtering matches comma boundaries, not substrings.** `LIKE '%recon%'`
  also matches `recon-followup`; the filter is
  `roles = ? OR roles LIKE '<role>,%' OR roles LIKE '%,<role>' OR roles LIKE '%,<role>,%'`.
  A unit test plants `recon-followup` next to `recon` and asserts only the exact
  matches come back.
- **`body_ref` is treated as untrusted.** It is an absolute path written at plugin
  install time, but it reaches the handler through a database row and a URL id.
  `_skill_body_path` resolves it, requires it to sit under
  `RP_SKILL_BODY_ROOT` (default `rip-data/plugins/installed`), rejects symlinks and
  non-files. A traversal-shaped id returns 400 `bad_skill_body_ref` and the body of
  `/etc/passwd` never appears in the response — asserted in the browser spec by
  checking the payload does not contain `root:`.
- **An unreadable table says why.** `phase14_unavailable` distinguishes
  "aux not configured", "aux file missing", "aux mount failed" and "migration not
  applied" instead of returning an empty list that looks like "no skills exist".

Live verification on the isolated stack (main.db + aux.db copy, dedicated API
process on 17811, token-scoped caller):

| Request | Result |
| --- | --- |
| `GET /api/skills?limit=5` | 200, `total=125`, roles come back as `["recon"]` |
| `GET /api/skills?role=recon` | 200, `total=20` |
| `GET /api/skills/active-scan` | 200, `roles=["recon"]`, `governance=ACTIVE` |
| `GET /api/skills/active-scan/body` | 200, `size_bytes=1742`, `sha256=4bb9b9f0…` |
| no token | 401 |
| `GET /api/skills/bad..id` | 404 |
| `GET /api/skills/nope-skill` | 404 |
| `GET /api/skills?governance=BOGUS` | 400 `bad_governance` |
| `GET /api/skills/..%2F..%2Fetc%2Fpasswd/body` | 400 `bad_skill_body_ref` |

Browser acceptance — `web/qa/rip3/skills.spec.ts`, 5 cases, all passing:

1. the catalogue comes from the API (asserts `total > 100` before checking the UI,
   so an empty seed cannot look like a pass);
2. role filtering reloads with the server's own count;
3. clicking a skill reads its body and the displayed size/hash match the API;
4. a traversal-shaped id is rejected and no file content leaks;
5. axe over `wcag2a/wcag2aa/wcag21a/wcag21aa/wcag22aa/best-practice` reports no
   serious or critical violations.

One test bug worth recording: the first version clicked `skill-row-active-scan`
directly, but the list is ordered by `updated_at DESC` with `limit=100` out of 125
rows, so the target was not on the first page. The fix is to type the keyword
first — not to raise the limit, which would only move the flakiness.

## Approved-graph STIX 2.1 export

The graph had a write face and a review face but no way out. 21,663 projected
relations sat in PostgreSQL with no path that could turn an operator's approval
into a STIX 2.1 Bundle another tool could read, so "the graph is interoperable"
was an untested claim.

### What was already there, and what was missing

Already present and unchanged: `workers/python/stix_interop_worker.py`
(`stix2.1.import.validate` / `stix2.1.export.validate`, 27 core types, 32 MiB
input, 10,000 objects), `plugin_orchestrator::register_stix_interop_tool` and
`run_stix_interop_tool`, and the pinned ATT&CK decoder ToolRun. What did not
exist was the layer between them: nothing turned approved rows back into STIX
objects, because the reverse of the projection mapping had never been written.

`intel_db::knowledge_graph::export_approved_stix_objects(pool, source_system,
limit) -> (Vec<Value>, StixExportReport)` is that layer. It reverses the
projection on four points that the projection itself establishes:

| Projection wrote | Export must recover |
|---|---|
| `source_entity_id` from the STIX object id | object `id` (never regenerated) |
| `canonical_key` from `external_references` | `external_references[0]` back |
| inverted direction for `MITIGATED_BY` / `SUPERSEDES` | original direction restored |
| `relation_evidence.stix_relationship_id` | the relationship's own id |

`StixExportReport` counts what could not be exported rather than dropping it
silently: `entities_without_stix_identity`, `relationships_without_stix_type`
(local-only types such as `USES_TOOL` have no STIX counterpart),
`relationships_with_detached_endpoints`.

### Three real defects found by running it

1. **The export allow-list rejected ATT&CK's own extension types.**
   `SUPPORTED_EXPORT_TYPES` listed only STIX 2.1 core types, so
   `x-mitre-detection-strategy` — an endpoint type in the projection mapping —
   failed with `-32008: unsupported STIX export object at index 2`. Every
   detection-strategy relationship was unexportable. Fixed by adding the seven
   `x-mitre-*` types.
2. **`stix2.parse` returns a plain `dict` for custom types**, so
   `getattr(item, "id", None)` was `None` and the worker rejected the object as
   "missing id" even after the allow-list was fixed. Fixed by reading the id
   from the mapping when the parse result is a dict.
3. **Export was not deterministic.** Two exports of the same approved slice
   produced different `bundle_sha256` values, because `stix2` fills `created`/
   `modified` with the current time and generates a random `bundle--` id. Fixed
   by deriving the bundle id with `uuid5` over the sorted object ids, and by
   adding `semantic_sha256` — a digest over the caller's declared content, key
   sorted, id sorted. `bundle_sha256` still changes per run and is documented as
   a byte digest; `semantic_sha256` is the identity of the slice.

A fourth defect was found in the read face while wiring the UI: `rp-graph-review
stats --source knowledge.attack-stix` returned `relations_by_status: {}` and
`relations_by_type: []` while `entities_by_type` was full. The relation queries
compared `relation_source = $1`, but that column holds
`stix2.1:knowledge.attack-stix:0.1.2`. Two faces of the same command used
different addressing, which is worse than having no statistics — the graph
looked empty on one axis and complete on another. Fixed with a namespaced
`LIKE '%:' || $1 || ':%'` predicate on both relation queries.

### Measured behaviour

CLI, against a clone of the production database (`rip_p6_export_e2e`), after
approving one evidence source and one relation through `rp-graph-review`:

```
rp-graph export --db migrations/platform.db --source knowledge.attack-stix
→ objects 3  sha b7b507e9…  types {attack-pattern: 1, relationship: 1,
                                   x-mitre-detection-strategy: 1}
```

Through the API, same clone:

| Request | Result |
|---|---|
| `GET /api/graph/export?source=knowledge.attack-stix` | 200, 3 objects, `report.relationships = 1`, `bundle_json` present |
| same request twice | identical `semantic_sha256` and `bundle_id`; `bundle_sha256` differs |
| `GET /api/graph/export?limit=99999` | 400 `bad_limit` |
| `GET /api/graph` | `APPROVED 1, CANDIDATE 21662` after the stats fix |

The production database is unchanged and still holds **0 APPROVED relations**
(`CANDIDATE 21985, REJECTED 2`). Exporting it returns `objects: 0` with an
explicit note instead of an empty Bundle — an empty bundle would read as
"exported successfully, nothing to say", which is not what zero approvals
means.

### Tests

- `crates/plugin-orchestrator/tests/stix_export.rs` (4): absent approvals are
  named rather than emitted as an empty bundle; unbounded limits are rejected;
  candidates are never exported even when their endpoints exist; an approved
  edge round-trips through the real STIX 2.1 validator with its original
  relationship id and direction.
- `workers/python/tests/test_stix_interop_worker.py` +3 (12 total): extension
  types are accepted, export is deterministic, the semantic digest ignores
  object order and changes with content.
- `apps/server/test_graph_api.py` +11 (65 in file): limit/source validation runs
  before any DSN check, blank limit means unspecified rather than zero, the CLI
  refusal keeps the inner code, timeout and spawn failure are distinguished.
- `web/qa/rip3/graph-export.spec.ts` (4): export returns the same semantic
  digest twice, the review view exposes the control and shows the digest, an
  out-of-range limit is a 400 rather than a silent clamp, axe clean.

Full rip3 Playwright suite: **27 passed**.

### What this does not establish

The production graph has no approved relations, so nothing has been exported
from production. The rehearsal proves the mechanism on a clone with a real
approval; it does not prove that an operator has approved the ATT&CK slice. The
`x-mitre-*` additions widen the export allow-list to ATT&CK's extension objects
only — arbitrary custom STIX types are still rejected.

## Research report ledger: the end of the chain was invisible

`intel-db::report_repo` has had `store_report` / `load_report` /
`list_reports_by_task` since the reports migration, and the production database
holds 12 reports across 7 tasks. **None of it was reachable.** `rp-ingest` only
exposes report *ingestion* verbs, the server's `API_ROUTES` had no report entry,
and no UI page mentioned reports. A user could see the task, build a plan, and
dispatch it, and then have nowhere to read what came out — the chain broke at
its last hop, exactly where the value is.

### What was added

| Surface | Endpoint / command | Notes |
|---|---|---|
| CLI | `rp-report list [--task T] [--workspace W] [--limit N]` | summaries only, `report_ir` never leaves the database |
| CLI | `rp-report show --report rep-…` | one report verbatim, plus its `format_exports` ledger |
| CLI | `rp-report tasks [--limit N]` | task ledger: `report_count`, `latest_report_id` |
| API | `GET /api/research/reports` | wraps `rp-report list`; `limit` 1..200, `task_id`/`workspace_id` pattern-checked |
| API | `GET /api/research/reports/<rep-id>` | wraps `rp-report show`; `rep-[A-Za-z0-9._:-]{1,120}` only |
| API | `GET /api/research/report-tasks` | wraps `rp-report tasks` |
| UI | `/research/reports` | ledger table + on-demand body; task ledger below |

Four load-bearing decisions:

1. **The list never carries `report_ir`.** Twelve full Report IRs is megabytes
   of body for a table that only needs id, task, title, finding count and
   timestamp. The summary is computed in SQL (`report_ir->>'title'`,
   `jsonb_array_length(report_ir->'findings')`) so the big column is never
   pulled into the process. The body is read only after a row is selected —
   the browser test asserts `report-detail` does **not** exist before the click.
2. **The page renders the IR as-is.** It does not resolve `rtis://` references,
   recompute any conclusion, or badge anything as verified — the same
   transparency rule `report_repo` states in its own module docs.
3. **Malformed input is rejected before the subprocess.** `bad_report_id` and
   `bad_limit` fire without spawning `rp-report`; a CLI test points at an
   unreachable DSN to prove the rejection precedes any connection attempt.
4. **No implicit default database.** `rp-report` refuses to run without
   `RP_PG_DSN` (`pg_dsn_missing`) rather than reading whatever happens to
   listen on `127.0.0.1:5432`.

### Measured

```
rp-report list --limit 2
  {"returned":2,"items":[{"report_id":"rep-18ec90795e492c220003",
   "task_id":"task-p6b-237054-1795969202361267593","title":"P6b 落库验收 roundtrip",
   "schema":"report-ir-v1","finding_count":0,"format_exports":[]}, …]}

rp-report show --report rep-18ec9078d92707e40000
  keys: appendix, attack_paths, coverage, executive_summary, findings,
        generated_at, language, methodology, properties, report_id,
        report_kind, schema_version, scope, task_ref, timeline, title

GET /api/research/reports?limit=2      → 200, items carry no report_ir
GET /api/research/reports/rep-…7e40000 → 200, report_ir returned verbatim
GET /api/research/reports/bogus        → 400 bad_report_id
GET /api/research/reports/rep-nope     → 404 report_not_found
GET /api/research/reports (no token)   → 401
```

The 404 is worth calling out: `rp-report` writes its error envelope to **stdout**
as `{"ok":false,"code":…,"message":…}`, and the first version of `_rp_report_json`
stringified the whole envelope, so the API returned the Python `dict` repr as the
message and lost the distinction between "missing" and "backend broken". The
handler now unwraps `code`/`message` and maps `report_not_found` → 404 explicitly.

### Tests

- `apps/server/test_research_reports_api.py` — 13 tests: envelope stripping,
  limit defaults and rejection before spawn, task/workspace pattern checks,
  `report_ir` returned verbatim, `bad_report_id` before spawn, 404 vs 422
  separation, inner `code` preserved on DSN failure, route registered read-only.
- `crates/intel-db/tests/rp_report_cli.rs` — 7 tests: help lists all three verbs
  and states the DSN requirement, usage errors exit 2, unknown verb exits 2,
  every DB verb refuses without `RP_PG_DSN`, malformed id/limit rejected before
  any connection, flag without value is a usage error.
- `web/qa/rip3/reports.spec.ts` — 5 browser tests: the ledger lists what the API
  actually holds (probed first, so an empty seed cannot pass silently), the body
  is fetched only after selection, an empty filter shows the empty state and
  fabricates no rows, the task ledger shows real counts, and axe is clean.
- `web/tests/workspaces.test.ts` — route count 29 → 30 for the new tab.

### What this does not establish

Reading a report is not validating it. The 12 stored reports include 4 whose
`report_ir` is a 105–113 byte stub with no `schema_version` — `rp-ingest report`
refuses those (verified: `report_ir schema validation failed: … missing field
schema_version`), so they are historical fixtures, not a defect in the read
face. No report in the database was produced by an end-to-end research run
through the platform; the read face proves the storage layer is reachable, not
that report generation works.

## Skill → tool dependency graph

125 skills and 146 `USES_TOOL` candidate edges had been in the repository for
weeks, and nothing could answer the only question that matters about them: does
this skill actually require this tool? The edges were written by
`rp-skill-map` and were only reachable by reading PostgreSQL directly.

### The chain that already existed

`scripts/security-intel/suggest_skill_tool_mappings.py` is a read-only generator:
it walks the 125 `skill` rows, opens each `body_ref` (all 125 resolve inside the
repo), and matches registered `tool_id` tokens against the body with three
strength classes — `command_invocation` (0.72), `tool_section_mention` (0.60),
`body_mention` (0.45) — plus a negative-polarity regex
(`不要|不使用|不能|禁止|避免|无需|无需|不应|切勿|do not|avoid|must not|cannot|not use`)
that zeroes the score. It writes nothing. Measured on the real database:

```
skills_total 125   skills_with_readable_body 125   registered_tools 22
candidate_skill_tool_pairs 146   skills_with_candidates 67
negative_mentions_excluded 6     activation_eligible_after_review 120
```

`rp-skill-map --input <report> [--apply]` is the writer, dry-run by default. It
only ever writes `CANDIDATE` relations and `UNREVIEWED` source assessments.
Applied against a clone: `relations_created 146`, and a second `--apply`
returned `relations_created 0 / relations_already_present 146` — idempotent.

### What was added

`rp-graph-review skill-tools [--skill SKILL] [--source SOURCE] [--status STATUS] [--limit N]`
and `GET /api/skills/graph`. Both filter to `relation_type = 'USES_TOOL'` with
`src.entity_type = 'skill'` — the 18,419 ATT&CK `USES` edges would otherwise
swamp the view and mean something entirely different. Default status is
`CANDIDATE`: approved edges are not a to-do list.

The response carries both shapes on purpose. `items` is one row per edge (with
`evidence_links`, `confidence`, `relation_source`), `skills` groups them per
skill — review is decided per skill, not per edge, so the grouped shape is what
an operator reads.

Real output for one skill:

```
GET /api/skills/graph?skill=active-scan
→ count 10, skill_count 1
  skill:active-scan → chisel ffuf frpc fscan gogo nmap nuclei pd-httpx subfinder suo5
```

### A defect found while wiring it

`rp-graph-review relations --source knowledge.attack-stix` returned nothing
because it compared `relation_source = $1` against a column that holds
`stix2.1:knowledge.attack-stix:0.1.2`. The same bug had already been fixed in
`stats` one round earlier, which is the actual lesson: the fix was applied at the
call site instead of at the addressing layer, so the next command reproduced it.
Both now use a namespaced predicate, and `handle_knowledge_graph` plus
`handle_skill_tool_graph` share one `_run_graph_review_cli` helper so the
`RP_PG_DSN` injection and the error-envelope unpacking exist once.

### Tests

- `apps/server/test_graph_api.py` +10 (75 in file): default status is
  `CANDIDATE`; the skill filter is forwarded; the CLI envelope keys are stripped;
  status is a closed vocabulary; the skill reference cannot escape its namespace
  (`../etc/passwd`, `a/b`, empty, 201 chars); limit is a positive integer;
  a blank limit falls back to the default; parameters are validated *before* the
  subprocess is spawned; a CLI refusal keeps its inner code; the route is
  registered read-only and never appears in `do_POST`.
- `web/qa/rip3/skills.spec.ts` +2 (7 in file): the API is probed for
  `count > 0` before the UI is trusted, then the panel must show the count and a
  real tool name; and the panel must always state a conclusion — either a list
  or the "no candidates yet" sentence, never an empty div, because "load failed"
  and "genuinely no dependencies" are different facts.

Full rip3 Playwright suite: **29 passed**.

### What this does not establish

146 candidate edges is the generator's lexical output, not a claim that those
skills need those tools. Nothing here approves an edge; approval still requires
a reviewer to decide `USES_TOOL` against a source that is itself approved, and
the graph still holds **0 APPROVED** `USES_TOOL` edges. The generator also only
matches tools that are registered in the `tool` table (22 rows), so a skill that
names an unregistered binary produces no candidate at all.

## Verification-plan execution dispatch

Until now the verification engine had a hole in its middle: a plan could be
created, listed, paused, resumed and cancelled over HTTP, and `execute-plan`
existed only as a CLI verb. An operator building a plan in the browser had to
open a terminal to make it run, and the page said so in a comment
(`ResearchPlansPage.tsx`: "执行派发入口（execute-plan）是 CLI 面").

`POST /api/research/plans/<plan_id>/execute` closes that hop without changing
execution semantics: it is the same `rp-verify execute-plan` invocation, behind
authentication, with the child process detached and its output written to a
JSONL log.

### Three decisions worth naming

1. **The operator supplies the template body, not a server path.** A nuclei
   template *is* the detection logic; the platform neither generates one nor
   lets a caller name a file on the server. Accepting a path would dress
   "read any file on this host" up as a template parameter — writing the body
   we were given narrows the attack surface instead of widening it.
2. **Dispatch is accepted, not completed.** A plan may run for minutes, item by
   item. The handler spawns and returns a poll pointer
   (`status_query`, `note: "accepted, not completed: ..."`), and the response
   deliberately carries no `result_status` or `verdict` field, so no client can
   mistake acceptance for a conclusion.
3. **Plan state is read before the spawn.** The first version returned 200 for a
   `completed` plan and, worse, for a plan id that does not exist — the failure
   then lived only in the JSONL log. A synchronous `plan-get` before dispatch
   turns both into `409 plan_not_ready` and `404 plan_not_found`.

### Live run against an isolated plan database

Real `rp-verify` subprocess, disposable `RP_DB_PATH`, port 17821:

```
POST /api/research/plans                     → 201 vp-20261201-145623-363-01a7
rp-verify item-add / plan-status --status ready     (CLI: the API has no item surface)
POST /api/research/plans/<id>/execute        → 200 pid 177769, template_sha256 a6262e53…
GET  /api/research/plans/<id>                → status completed, events 9
                                              items [('NOT_TESTED','tool_unavailable')]
```

Rejections, all live: no token → 401; `nope` → 400 `bad_plan_id`; `{}` → 400
`bad_template`; template without `author:` → 400 `bad_template_shape`; template
over 64 KiB → 400 `template_too_large`; `network: "host"` → 400 `bad_network`;
`completed` plan → 409 `plan_not_ready`; unknown id → 404 `plan_not_found`.

### Why the item is NOT_TESTED, not NOT_REPRODUCED

The run reaches a terminal state and writes both Evidence frames
(`provider_result` + `normalized_result`), but the result is
`tool_unavailable`: the Manifest, `provider.rs:210` and the YAML twin all pin
`localhost/rip-nuclei@sha256:9ff41ce9…`, while the image on this host is
`sha256:6865c892…`. Refusing to run an unpinned image is the correct behaviour —
it is the pin doing its job — but it means **no positive nuclei conclusion can
be produced on this machine** until the ledger is reconciled. That is recorded
here rather than papered over with a passing status.

### Tests

- `apps/server/test_plan_execute.py`, 13 cases: plan-id shape (including
  `"VP-2026"` and `"vp-"`, which the first prefix-only check let through to a
  502); unknown body fields; template required / must be a string / bounded /
  must carry `id:`, `info:`, `author:`, `description:` (each named in the
  message); `network` closed vocabulary; **state read before dispatch** (409 and
  404 paths); missing binary → 503 *and* no template written to disk; acceptance
  payload carries the poll pointer and no result field; template written once
  with a matching digest and mode `0o600`; argv carries plan/template/workspace/
  network; route sits inside the auth gate.
- `web/qa/rip3/plan-execute.spec.ts`, 5 browser cases: a draft plan is refused
  with 409 rather than accepted; empty template and `network: "host"` are
  refused; a template missing `author:` is refused with the field named; a
  ready plan dispatches from the page and the note says 已受理 + 五态 (the
  test seeds `ready` through the CLI boundary, because that hop genuinely does
  not exist in HTTP — it is the seam under test); axe clean.

Full rip3 Playwright suite: **35 passed**.

### Failure recovery and trace continuity (measured, not designed)

Three failure shapes were driven for real against an isolated plan database.

**1. Terminal plans are frozen.** `plan-status --status ready` on a completed
plan returns `{"error":{"code":"plan_status","message":"guard rejected: plan
<id> is terminal (completed)"}}` with exit 1. There is no "re-run the whole
plan" verb, which is the right shape: a plan is a record of a verification
attempt, not a job definition to be replayed.

**2. Resume skips judged items.** A two-item plan was built, one item was
pre-judged with `result-set --status NOT_REPRODUCED --reason "pre-judged by
operator before resume"`, and then `execute-plan` ran:

```
{'dispatched': 1, 'resumed_skipped': 1, 'budget_skipped': 0, 'stopped_by': None}
pre-judged item: result_status NOT_REPRODUCED, tool_run_id None   ← untouched
other item:      result_status NOT_TESTED,    tool_run_id rn-verify-2026…
                 + 2 Evidence frames (provider_result, normalized_result)
```

The judged item kept its status *and* its `tool_run_id: None` — resume did not
re-dispatch it, so an operator's earlier conclusion is not silently replaced by
a later machine pass. That is the property the "idempotent resume" claim rests
on.

**3. A missing template is INCONCLUSIVE, not NOT_REPRODUCED.**
`execute-plan --template /tmp/definitely-missing.yaml` exits 0, dispatches zero
items, and settles the plan to `completed` with the item at `INCONCLUSIVE` /
`tool_unavailable`:

```
execution failed: inconclusive (no findings must not be inferred)
(template copy failed: No such file or directory (os error 2))
```

It writes exactly one Evidence frame (`log_excerpt`,
`content_hash 25d73f07cb55…`) plus two `result_assigned` events — one for the
inconclusive settlement, one recording `{"dispatch":"rejected","reason":"template
copy failed: …"}`. "I could not run the check" and "the check ran and found
nothing" stay distinct; collapsing them would manufacture a negative finding out
of an infrastructure failure.

**4. The same pause/resume/cancel also works over HTTP.** The CLI evidence below
is repeated through the API on a 600-item plan dispatched by
`POST /api/research/plans/<id>/execute` and interrupted by
`POST /api/research/plans/<id>/pause` from a second process:

```
dispatch  → pid 227328, accepted
pause     → {"status": "paused"}
          items: 42 NOT_TESTED, 558 unjudged
resume    → {"status": "ready"} → re-dispatch pid 227982
          items: 600 NOT_TESTED, plan completed
```

Re-dispatch after resume is a *new* accepted execution (new pid), and it still
skips the 42 already-judged items — `42 + 558 = 600` with no item judged twice
and none left over.

**5. Pause and cancel actually land mid-dispatch (CLI path).** A 600-item plan was built
and dispatched, then interrupted from a second process while the first was still
working. Both interrupts are observed by the item-boundary check, not by
cooperative shutdown:

```
pause  @ 2.5s → plan vp-…01dc = paused
         {"dispatched": 40, "stopped_by": "paused"}
         items: 40 NOT_TESTED, 560 unjudged
resume → {"dispatched": 560, "resumed_skipped": 40, "stopped_by": null}
         items: 600 NOT_TESTED, plan completed      ← the 40 are not re-run

cancel @ 2.5s → plan vp-…004c = cancelled
         {"dispatched": 41, "stopped_by": "cancelled"}
         items: 41 NOT_TESTED, 559 unjudged, plan cancelled (terminal)
```

Two things this pins down that a design description cannot: the interruption
costs exactly the item in flight (40 and 41 completed items, then stop), and the
untouched items keep `result_status: null` rather than being mass-written as
`NOT_TESTED`. "Never assessed" and "assessed and inconclusive" stay different
values. Cancelling a plan is therefore *not* a way to launder a pile of untested
items into a finished plan.

The `paused`-then-resumed run also shows the count arithmetic closing exactly:
40 skipped + 560 dispatched = 600, with no item judged twice.

### What the browser test does and does not claim

The paused-state spec drives `plan-pause` through the CLI to put a plan in
`paused`, then asserts the row offers 恢复 and 取消 and has **no** 执行 button,
and that clicking 恢复 really flips the server to `ready`. It deliberately does
not claim to catch a *live* dispatch: on this host the pinned nuclei image is
absent, so every item settles in milliseconds and a 600-item plan finishes
before the page's 5-second list poll can ever render `executing`. Faking that
window with an artificial delay in the product would be worse than leaving the
gap named — the mid-flight interruption itself is proven at the engine boundary
(item 5 below, 40/41 items then stop), which is where the check actually lives.

**Trace continuity is intact.** Reading `event-list` for the successful plan,
every execution-side event carries the same `trace_id`
(`tr-exec-20261201-151247-…`) and the same `tool_run_id`
(`rn-verify-202612011512477750214`):

```
plan_created        item None  run None  trace
item_planned        item vi-…747-03de
item_planned        item vi-…775-0214
result_assigned     item vi-…747-03de        (the pre-judged one)
plan_status         draft → ready
plan_status         ready → executing
evidence_collected  item vi-…775-0214  run rn-verify-…000214  trace tr-exec-…  ×2
result_assigned     item vi-…775-0214  run rn-verify-…000214  trace tr-exec-…
dispatched          item vi-…775-0214  run rn-verify-…000214  trace tr-exec-…
plan_status         executing → completed
```

The same events come through `GET /api/research/plans/<id>` (8 events, full
`payload`), so the browser can reconstruct what happened without shelling out.

## Remaining API matrix

- Research: plan create → read → **execute dispatch** → status → pause/resume/cancel **→ report read-back** are covered end-to-end on isolated data (the execute hop is accepted-not-completed; the recovery matrix — terminal freeze, mid-dispatch pause/resume/cancel, judged-item skip, missing-template INCONCLUSIVE — is measured). Remaining: **task creation** and **report generation** by the platform itself (the read face exists; nothing yet produces a report end to end), citation surfacing, and provider retry.
- Knowledge: search, detail, source/provenance, relation, candidate review, publish and post-publish search.
- Tool: list/detail/health, authorized local ToolRun creation, status, cancellation, caller attribution, Evidence detail and Evidence payload retrieval from the Storage Ref are covered. Remaining: cancelling a genuinely *running* run (needs a long-running T0 fixture — no current T0 tool can be caught mid-flight).
- Skill: list/detail/body and the skill→tool dependency view (CLI + API + UI) are covered, and 146 `USES_TOOL` candidate edges are materialised in the graph. Remaining: approving those edges (0 are approved), and invocation of a skill's declared tool chain.
- Evidence/Graph: list/detail/hash, relation provenance, generic typed STIX graph import, approved-graph STIX 2.1 export (CLI + API + UI) and semantic-digest determinism are covered. Remaining: exporting the ATT&CK slice from *production* (needs real human approvals — the graph holds 0 APPROVED relations by design), and importing an exported bundle back through `/api/knowledge-ingestions`.
- Evaluator: all dimensions, rationale, missing dimensions and final gate state.
- Failure recovery: terminal-plan freeze, **mid-dispatch pause/resume and cancel over both CLI and HTTP**, resume-with-judged-items skipping, and the missing-template INCONCLUSIVE path are covered with live runs; execution-side events carry a consistent `trace_id`/`tool_run_id` in both `event-list` and the plan detail API, and the paused-state affordance (resume + cancel present, execute absent) is covered in the browser. Remaining: retry of a genuinely failed provider call, and a browser-driven interrupt of a *live* dispatch (the local nuclei pin makes items settle in milliseconds, so the 5s list poll cannot catch `executing`).

All mutating acceptance cases must continue to use isolated test data and an explicit test caller. No production DB writes are permitted.
