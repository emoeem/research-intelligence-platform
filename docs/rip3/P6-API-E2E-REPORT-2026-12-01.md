# P6 API Live Acceptance Report

Date: 2026-12-01
Harness: `apps/server/selftest_rip3_p6_e2e.sh`
Environment: isolated local API, temporary auth token, temporary SQLite copies, Vite proxy

## Scope

The harness copied `migrations/platform.db` into mode-0700 temporary storage for both primary and auxiliary API reads. It did not modify the original database, production PostgreSQL, RTIS state or the QREL review sidecar.

Authenticated read checks covered:

- Overview, stats, resources, reviews, tasks.
- Knowledge, tools, MCP catalog.
- Runs, runtime, agents, agent runs.
- Workflows, workflow runs, plugins, projects.
- Research assets, plans.
- Retrieval evaluation and QREL review index.
- Metrics.

Write-path coverage includes authenticated draft-plan creation through rp-verify, a human-gated Workflow Studio run through pause/resume/Trace, and one read-only T0 knowledge ToolRun through direct API, Tool Detail UI and Workflow Studio, with persisted records verified through Run list/detail APIs. Negative contract checks cover missing authentication, invalid plan input, required trace/research query scopes and QREL batch creation while no ungraded QREL source snapshot is configured.

## Result

<badge color="success">Live API checks passed</badge>

| Response | Count | Interpretation |
|---|---:|---|
| HTTP 200 | 156 | Expected successful API reads and UI-backed API requests |
| HTTP 201 | 4 | Expected isolated draft-plan and ToolRun creation responses |
| HTTP 401 | 2 | Expected unauthenticated read and ToolRun rejection |
| HTTP 400 | 5 | Expected invalid plan/tool input and missing identifier/scope validation |
| HTTP 499 | 58 | Expected browser GET cancellations during navigation/unmount; no non-GET client aborts |
| HTTP 503 | 1 | Expected: no approved ungraded QREL task snapshot configured |
| Unexpected HTTP 5xx | 0 | The separately listed QREL 503 is the only expected server-side 5xx |

The `/api/plugins/trust-policy` route initially returned 502. The default Cargo invocation in `rp_server.py` still referenced the retired `plugin-runtime` package. It was corrected to `plugin-orchestrator`, locked by `test_plugin_cli_config.py`, and passed the next live run.

## Boundaries

- QREL human-review writes were not enabled; no QREL review database or task snapshot was created.
- Write coverage includes isolated draft-plan creation, a human-gated workflow run, and one explicitly read-only T0 knowledge-search ToolRun (`rip.kb.keyword_search`, network mode none). The worker reads the repository's local platform.db in read-only mode; ToolRun/workflow records and the generated Evidence record are written only to the temporary AUX_DB. No security scanner is executed, no Evidence is published to the knowledge base, no knowledge graph is mutated, and no production data is written.

## Reproduction

Run:

```bash
bash apps/server/selftest_rip3_p6_e2e.sh
```

The script cleans temporary server processes, tokens, database copies, audit log and screenshot artifacts on exit.


## Latest execution update (2026-12-01)

- The isolated harness now passes **14/14 Playwright tests**.
- API audit recorded **226 requests**: 156 HTTP 200, four HTTP 201 writes, two
  expected 401, five expected 400, 58 browser GET cancellations (HTTP 499), and
  one expected 503 because the QREL reviewer/source snapshot is deliberately
  not configured. All 58 client aborts were GETs; there were zero non-GET aborts
  and zero unexpected 5xx. The harness requires that the sole 503 is exactly
  `POST /api/qrel-review/batches`; any other 5xx/503 fails the run.
- New write-path coverage: authenticated `POST /api/research/plans` creates a
  draft through `rp-verify plan-create`; the API and CLI are explicitly bound
  to the same isolated `RP_DB_PATH` and repository root. Invalid titles and
  unsafe identifiers are rejected before the CLI is invoked.
- ToolRun coverage now includes authenticated direct API submission, Tool
  Detail UI submission, and Workflow Studio tool-node dispatch. All use the same
  read-only T0 knowledge-search tool; tests verify persisted ToolRun IDs, tool
  ID, SUCCEEDED state, workflow Trace correlation, Evidence ID persistence and
  Run list/detail visibility, and browser navigation to Run detail.
- A real Workflow Studio workflow definition is saved, run, paused at a human
  approval node, resumed with reviewer input, and observed to reach
  `succeeded`; the API acceptance separately verifies the resulting Trace
  resource.
- Fixed a data-plane selection bug in `/api/runs`: when both main and aux
  databases contain an empty/non-empty `tool_run` table, detail now searches
  both and the list merges both stores with main-first duplicate resolution.
  Three regression tests cover aux detail fallback, cross-store list merge and
  legacy caller-column filtering.
- Existing auth/read surfaces, identifier/scope rejection,
  evaluator-vs-ground-truth distinction, and QREL reviewer guard remain covered.
- axe-core WCAG 2.0/2.1/2.2 A/AA and best-practice checks run on representative
  routes; no serious/critical violations.
- This now verifies draft-plan creation, a human-gated workflow, and the same
  read-only ToolRun through direct API, Tool Detail UI and Workflow Studio UI,
  but not the full six business journeys.
  Research task execution, Evidence publication, graph review/write, STIX graph
  workflows, and failure/recovery still need dedicated isolated scenarios.
  P6 remains PARTIAL.
