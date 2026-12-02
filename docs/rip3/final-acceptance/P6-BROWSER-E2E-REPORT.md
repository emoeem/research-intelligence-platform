# P6 Browser End-to-End Report

Date: 2026-12-01  
Status: **PARTIAL — ToolRun UI/API, plan creation and human-gated workflow/trace are covered; remaining business scenarios are still open**

## Verified browser/API acceptance

The isolated live Playwright harness now has fourteen tests (seven API + seven browser):

1. Rejects missing credentials and serves authenticated read surfaces.
2. Creates a T0 ToolRun through the authenticated API, rejects missing credentials and malformed fields, and reads the persisted Run record back.
3. Creates a draft research verification plan through the API and reads its detail back.
4. Executes a read-only knowledge ToolRun through Workflow Studio's API-backed workflow path and exposes the resulting Run.
5. Creates a workflow, runs to awaiting_approval, resumes with explicit approval, verifies succeeded state and fetches the trace.
6. Enforces required identifiers and query scopes.
7. Keeps evaluator characterization distinct from human ground truth.
8. Audits representative workspaces for serious accessibility violations.
9. Creates a draft plan from the Research Plans workspace UI and verifies it appears in the list.
10. Runs a T0 local ToolRun from Tool Detail, opens the Evidence detail page, verifies the SHA-256 display and opens the Run record.
11. Runs and resumes a human-gated workflow from Workflow Studio.
12. Runs a read-only ToolRun from Workflow Studio and opens its Run detail.
13. Renders evaluator evidence and protects human-review controls.
14. Opens all core workspaces without route crashes or server errors.

Result: **14/14 passed**.

The harness uses a real API/Vite proxy and isolated SQLite copies. ToolRun UI/API tests use a local, read-only T0 keyword-search tool; no external scanner, arbitrary host command or network-capable tool is dispatched.

## ToolRun execution policy

- Tool Detail exposes a JSON input editor and a Run action only when the catalog entry is ACTIVE, VALIDATED/ENABLED and permission tier T0.
- Server-side checks are authoritative: repo-owned manifest, kind=tool, permission_level=T0, network.mode=none, no secrets, supported local runtime, approved catalog state and 64 KiB request cap.
- The API delegates to rp-tool → rp-mcp → Tool Engine; it does not duplicate tool dispatch or write ToolRun records directly.
- ToolRun state is persisted only in the configured independent run DB (RP_TOOL_RUN_DB or RP_AUX_DB); the main catalog DB remains separate.
- Result view links to Run detail and Evidence. Higher-tier, network-capable and secret-bearing tools remain blocked from this generic UI entry point.

## Accessibility and network checks

- axe-core WCAG 2.0/2.1/2.2 A/AA and best-practice scans run on the home, QREL Review, Knowledge and Tools routes.
- No serious or critical violations were found.
- Repeated API audits: 223–226 requests; 4 HTTP 201, 2 HTTP 401, 5 HTTP 400, one expected HTTP 503; HTTP 499 responses (58–59 per run) were GET cancellations.
- The harness reported zero unexpected client aborts and zero unexpected 5xx.
- Console/page errors and API 5xx checks remain enabled for the core workspace route pass.

## Still outstanding

A. Research task: create → plan → execute → trace → Evidence → citations → report. Draft plan creation/read and workflow trace slices exist; full Research task/report execution remains.  
B. Tool execution: UI/API local T0 ToolRun is verified. Run status/cancel controls, broader safe local tools and full Evidence payload retrieval from Storage Ref remain. Evidence metadata/hash/source/run provenance is now verified through the live detail API and browser page. Network tools still require separate per-tool scope/authorization/egress acceptance.  
C. Knowledge governance: search → source → relation → review → publish → verify search.  
D. Skill graph: search → dependencies → Tool/Knowledge/Workflow/VerificationRule → execution test.  
E. Evaluator: full Accuracy, Source Quality and Reproducibility dimensions → scoring rationale → missing dimensions → final state. Reproducibility manifest completeness is covered separately; automatic capture/persistence/replay, Accuracy and Source Quality remain incomplete.  
F. Failure recovery: interrupted/failed state → resume/retry → trace continuity → Evidence integrity. The human approval pause/resume test is not a substitute for process interruption recovery.

Acceptance of the remaining scenarios still requires live API-backed data, Playwright assertions, console/network checks, accessibility checks, screenshots and cleanup of all temporary resources. A static page render or mocked API response is not an end-to-end pass.
