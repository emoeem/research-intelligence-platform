# P6 ToolRun UI and API Acceptance Report

Date: 2026-12-01  
Status: **ACCEPTED FOR THE RESTRICTED T0 LOCAL TOOL SLICE**

## Delivered

- Authenticated POST /api/tool-runs.
- Tool Detail JSON input editor, Run action, execution state, result JSON, Run detail link and Evidence link.
- Server-side eligibility checks for repository-owned Manifest, tool kind, T0 permission, network.mode=none, no secrets, python_worker runtime, ACTIVE governance and VALIDATED/ENABLED lifecycle.
- Strict request fields, stable IDs, JSON-object input and 64 KiB input cap.
- Manifest resource timeout is honored with a bounded server-side ceiling.
- Dispatch reuses rp-tool → rp-mcp → Tool Engine; rp-server does not implement a second tool runner and does not write ToolRun rows directly.
- ToolRun database must be explicitly configured through RP_TOOL_RUN_DB or RP_AUX_DB and must be a distinct file from RP_DB_PATH. Both resolved path equality and same-file/inode equality are denied.
- Main catalog database is passed separately to the existing Tool Engine; runtime records are written only to the independent run database.
- The API bridge forwards the already-validated Bearer key to rp-tool through a process environment variable only. rp-tool uses an ephemeral token for ordinary local CLI use, but uses the forwarded caller key when called by the API. rp-mcp resolves the caller against the copied main DB and Tool Engine.submit_for_caller persists tool_run.caller_id.

## Live acceptance

- Tool: rip.kb.keyword_search (read-only keyword search, T0, network:none, no secrets).
- API: missing credentials → 401; valid local run → 201/SUCCEEDED with rn-* run ID and ev-* Evidence ID; GET /api/runs retrieves the persisted ToolRun and verifies caller_id=caller-rip3-p6-e2e; malformed request fields → 400.
- Browser: Tool Detail JSON input → Run → succeeded result → Evidence detail page → SHA-256 verification → Run detail; Workflow Studio tool-node dispatch → Run detail also passed. 14/14 total isolated Playwright tests passed.
- Repeated API audits: 223–226 requests; stable 4 HTTP 201, 2 HTTP 401, 5 HTTP 400 and one expected HTTP 503; 58–59 HTTP 499 responses per run were GET cancellations; zero non-GET client aborts and zero unexpected 5xx.
- Python server suite: 58/58 passed; Tool Evidence detail tests: 3/3; Python Worker suite: 252/252 passed; Web typecheck, 23 Vitest files / 160 tests and Vite production build passed.
- Rust formatting, Clippy and builds for tool-registry/rp-tool and mcp-server/rp-mcp passed.

## Explicit limits

- This is not approval to run network-capable tools from the generic Tool Detail UI. Network tools and T1+ tools remain blocked here and need individual authorization, argv, scope, egress, budget, cancellation and Evidence acceptance.
- Caller attribution is persisted for mapped caller keys. The legacy static RP_AUTH_TOKEN path remains backward-compatible and its HTTP access audit continues to label that path as default; the same key can still resolve a mapped caller for ToolRun attribution when present in api_key.
- UI status refresh/cancel controls are not implemented in this slice.
- Unified Evidence detail supports ev-* Tool Engine records and re-* rp-verify records. The live API/browser verifies SHA-256, storage_ref, source_pk, captured_by, trace_id and related Run. Raw payload is shown only when payload_json is present; file-backed ToolRun Evidence can be fetched on demand from the Storage Ref payload endpoint, while opaque Artifact URIs remain unavailable.

## Safety

- All live writes used the harness's temporary isolated SQLite copies.
- The main catalog database was never used as the ToolRun write store.
- No network scanner, exploitation workflow, bulk ingestion, production database write, Git commit or push was performed.
