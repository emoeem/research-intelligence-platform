import { expect, test } from "@playwright/test";

const reportId = "rep-browser-report-001";
const taskId = "task-browser-report-001";
const evidenceId = "re-browser-evidence-001";

test("research reports load body, evidence links, and incomplete evaluation only after selection", async ({
  page,
}) => {
  let detailRequests = 0;
  let evaluationRequests = 0;

  await page.addInitScript(() => localStorage.setItem("rip_auth_token", "visual-test-token"));
  await page.route("**/api/research/reports**", async (route) => {
    const url = new URL(route.request().url());
    if (url.pathname.endsWith("/evaluation")) {
      evaluationRequests += 1;
      await route.fulfill({
        json: {
          available: true,
          report_id: reportId,
          evaluation_status: "INCOMPLETE",
          assessment: {
            overall_status: "INCOMPLETE",
            dimensions: {
              report_ir_schema: { status: "COMPLETE" },
              accuracy: { status: "INCOMPLETE", score: null },
              source_quality: { status: "INCOMPLETE", score: null },
              reproducibility: { status: "INCOMPLETE", score: null },
            },
          },
        },
      });
      return;
    }

    if (url.pathname.endsWith(`/reports/${reportId}`)) {
      detailRequests += 1;
      await route.fulfill({
        json: {
          available: true,
          report_id: reportId,
          task_id: taskId,
          created_at: "2026-12-02T10:00:00Z",
          format_exports: {},
          report_ir: {
            schema_version: "1",
            report_id: reportId,
            findings: [],
            properties: {
              rip: {
                evidence_refs: [
                  {
                    evidence_id: evidenceId,
                    artifact_id: "art-browser-evidence-001",
                    tool_run_id: "run-browser-evidence-001",
                    trace_id: "trace-browser-evidence-001",
                    uri: "ripartifact://run-browser-evidence-001/art-browser-evidence-001",
                    content_hash: "a".repeat(64),
                    evidence_type: "normalized_result",
                    item_id: "vi-browser-evidence-001",
                  },
                ],
              },
            },
          },
        },
      });
      return;
    }

    await route.fulfill({
      json: {
        available: true,
        returned: 1,
        items: [
          {
            report_id: reportId,
            task_id: taskId,
            title: "Browser report contract",
            finding_count: 0,
            created_at: "2026-12-02T10:00:00Z",
          },
        ],
      },
    });
  });
  await page.route("**/api/research/report-tasks*", (route) =>
    route.fulfill({
      json: {
        available: true,
        returned: 1,
        items: [
          {
            task_id: taskId,
            workspace_id: "default",
            report_count: 1,
            latest_report_id: reportId,
            first_seen_at: "2026-12-02T10:00:00Z",
            last_seen_at: "2026-12-02T10:00:00Z",
          },
        ],
      },
    }),
  );

  await page.goto("/research/reports");
  await expect(page.getByTestId(`report-row-${reportId}`)).toBeVisible();
  await expect(page.getByTestId("report-detail")).toHaveCount(0);
  expect(detailRequests).toBe(0);
  expect(evaluationRequests).toBe(0);

  await page.getByTestId(`report-row-${reportId}`).click();
  await expect(page.getByTestId("report-detail-ir")).toContainText(reportId);
  await expect(page.getByTestId("report-evaluation-status")).toContainText("INCOMPLETE");
  await expect(page.getByRole("link", { name: evidenceId })).toHaveAttribute(
    "href",
    `/research/evidence/${evidenceId}`,
  );
  expect(detailRequests).toBe(1);
  expect(evaluationRequests).toBe(1);
});
