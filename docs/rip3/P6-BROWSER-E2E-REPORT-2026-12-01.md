# P6 Browser Live Acceptance Report

Date: 2026-12-01
Harness: `web/playwright.rip3.config.ts`
Spec: `web/qa/rip3/live.spec.ts`

## Result

14/14 Playwright tests passed.

The browser opened these 11 core routes with an authenticated temporary token:

- Overview
- Projects
- Knowledge
- Tools
- Runs
- Runtime
- Plugins
- Research
- Agents
- Workflows
- Settings

The QREL review page was additionally checked for:

- The automated retrieval evaluation panel.
- Explicit non-human-ground-truth labeling.
- The 42-query / 301-row snapshot figures.
- Correct page heading.
- No browser page errors.
- No unexpected API responses with status >= 500; the only 503 is the expected QREL batch response when no reviewer-backed snapshot is configured.

The Plugins workspace exercised `/api/plugins/trust-policy`, which exposed the stale Cargo package invocation; that API bug was fixed and reverified.

## Safety and evidence handling

- The API token is generated per run.
- Browser and API use only the temporary database copies.
- Screenshots and Playwright artifacts are written under the temporary directory and removed at exit.
- No production DB, production QREL review store or external target was modified.
- One explicitly read-only T0 `rip.kb.keyword_search` ToolRun was exercised through authenticated API submission, the Tool Detail UI, and a Workflow Studio tool node (network mode none); its Run detail was opened in the browser. The worker reads the repository's local platform.db read-only, while ToolRun/workflow state is written only to the temporary AUX_DB. No network scan was triggered.

## Remaining P6 scope

This is a real live route/render/API slice with three business paths now covered: draft verification-plan creation, a human-gated Workflow Studio run through approval/resume, and one read-only knowledge ToolRun exercised through direct API, Tool Detail UI and Workflow Studio with Run detail navigation. Research task execution, Evidence publication, graph review/write operations, STIX graph Import/Export and task failure/recovery still need dedicated E2E scenarios.


## Latest execution update (2026-12-01)

- The isolated live suite passes **14/14 Playwright tests**.
- The Research Plans browser flow creates a real `draft` through the authenticated
  API and verifies that the new row appears in the UI.
- The Workflow Studio browser flow loads a real saved definition, starts a run,
  observes the `awaiting_approval` gate, submits reviewer input, and verifies
  the run reaches `succeeded`. The run detail renders its Trace link.
- ToolRun browser coverage verifies direct Tool Detail submission and Run
  detail navigation, plus Workflow Studio tool-node dispatch and Run detail.
  API checks verify direct ToolRun creation, tool ID, status, generated
  Evidence ID/linkage, workflow Trace correlation and Run list/detail visibility.
- The human-gate API companion verifies the workflow run's Trace ID and reads
  the Trace resource successfully.
- API audit: 226 requests (156 HTTP 200, four HTTP 201, two expected 401,
  five expected 400, 58 expected GET cancellations/HTTP 499 during browser
  navigation, one expected 503 only for `POST /api/qrel-review/batches`), zero
  unexpected 5xx and zero non-GET client aborts.
- axe-core WCAG 2.0/2.1/2.2 A/AA and best-practice checks on representative
  routes report no serious/critical violations.
- Still not covered end-to-end: broader Research task execution, Evidence
  publication, graph relation review/write, STIX graph Import/Export journeys,
  and task failure/recovery. P6 remains PARTIAL.
