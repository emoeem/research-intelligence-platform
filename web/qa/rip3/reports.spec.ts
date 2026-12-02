import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

/** P6 研究报告台账的浏览器面。
 *
 *  为什么先探 API：`reports` 表的内容随运行变化，若直接断言「表格里有一行」，
 *  一个空的 seed 会让测试以「没有东西可看」的方式通过——这不是验收，是沉默。
 *  先经 API 确认服务端确实有报告，再断言界面把它们显示出来。 */

const token = process.env.RIP_TEST_TOKEN ?? "";
const apiBase = process.env.RIP_TEST_API_BASE ?? "";
const auth = { Authorization: `Bearer ${token}` };

interface ReportList {
  available?: boolean;
  returned?: number;
  items?: Array<{ report_id: string; task_id: string; title?: string | null }>;
}

interface ReportEvaluation {
  report_id: string;
  evaluation_status: string;
  assessment: {
    overall_status: string;
    dimensions: Record<string, { status: string; score?: number | null }>;
  };
}

test.describe("research report ledger", () => {
  test.beforeEach(async ({ page }) => {
    await page.addInitScript((value) => localStorage.setItem("rip_auth_token", value), token);
  });

  test("lists the reports the server actually holds", async ({ page, request }) => {
    const response = await request.get(`${apiBase}/api/research/reports?limit=5`, {
      headers: auth,
    });
    expect(response.status()).toBe(200);
    const payload = (await response.json()) as ReportList;
    expect(payload.available).toBe(true);
    expect(payload.returned ?? 0).toBeGreaterThan(0);
    const first = payload.items?.[0];
    expect(first?.report_id).toMatch(/^rep-/);

    await page.goto("/research/reports");
    await expect(page.getByRole("heading", { name: /研究报告台账/ })).toBeVisible();
    await expect(page.getByTestId("reports-list")).toBeVisible();
    await expect(page.getByTestId(`report-row-${first!.report_id}`)).toBeVisible();
    await expect(page.getByTestId("reports-scope-note")).toContainText("不解析 rtis://");
  });

  test("opens a report body only after it is selected", async ({ page, request }) => {
    const response = await request.get(`${apiBase}/api/research/reports?limit=1`, {
      headers: auth,
    });
    const payload = (await response.json()) as ReportList;
    const reportId = payload.items?.[0]?.report_id ?? "";
    expect(reportId).toMatch(/^rep-/);
    const evaluationResponse = await request.get(
      `${apiBase}/api/research/reports/${encodeURIComponent(reportId)}/evaluation`,
      { headers: auth },
    );
    expect(evaluationResponse.status()).toBe(200);
    const evaluation = (await evaluationResponse.json()) as ReportEvaluation;
    expect(evaluation.report_id).toBe(reportId);
    expect(evaluation.evaluation_status).toBe("INCOMPLETE");
    expect(evaluation.assessment.dimensions.accuracy.status).toBe("INCOMPLETE");
    expect(evaluation.assessment.dimensions.source_quality.score).toBeNull();

    await page.goto("/research/reports");
    // 未选中前不请求正文：台账页不该在打开时就拉一份兆级 IR。
    await expect(page.getByTestId("report-detail")).toHaveCount(0);

    await page.getByTestId(`report-row-${reportId}`).click();
    await expect(page.getByTestId("report-detail")).toBeVisible();
    // 断言「正文真的到了」而不是断言某个字段名：库里 12 份报告形状不一致
    // （早期 4 份只有 tag/title/schema/findings，后续才有完整 Report IR），
    // 把某个键名写死会让测试在数据演进后假失败。
    const ir = page.getByTestId("report-detail-ir");
    await expect(ir).toBeVisible();
    const text = (await ir.textContent()) ?? "";
    expect(text.trim().startsWith("{")).toBe(true);
    expect(text.length).toBeGreaterThan(8);
    const reportIr = JSON.parse(text) as {
      properties?: { rip?: { evidence_refs?: Array<{ evidence_id: string }> } };
    };
    const evidenceRefs = reportIr.properties?.rip?.evidence_refs ?? [];
    if (evidenceRefs.length > 0) {
      await expect(page.getByTestId("report-evidence-references")).toBeVisible();
      await expect(
        page.getByRole("link", { name: evidenceRefs[0].evidence_id, exact: true }),
      ).toHaveAttribute(
        "href",
        `/research/evidence/${encodeURIComponent(evidenceRefs[0].evidence_id)}`,
      );
    }
    await expect(page.getByTestId("report-detail-meta")).toContainText("导出台账");
    await expect(page.getByTestId("report-evaluation")).toBeVisible();
    await expect(page.getByTestId("report-evaluation-status")).toContainText("INCOMPLETE");
  });

  test("filters by task and never fabricates rows", async ({ page }) => {
    await page.goto("/research/reports");
    await expect(page.getByTestId("reports-count")).toContainText("份");

    await page.getByTestId("reports-task-filter").fill("task-does-not-exist-anywhere");
    await expect
      .poll(async () => (await page.getByTestId("reports-list").count()) > 0, {
        timeout: 15_000,
      })
      .toBe(false);
    // 空过滤只允许出现空态文案，不允许出现占位报告行。
    await expect(page.getByText(/没有已落库的报告/)).toBeVisible();
  });

  test("shows the task ledger with real report counts", async ({ page }) => {
    await page.goto("/research/reports");
    await expect(page.getByTestId("report-tasks")).toBeVisible();
    await expect(page.getByTestId("report-tasks")).toContainText("task-");
    await expect(page.getByTestId("report-tasks")).toContainText("最近报告");
  });

  test("is free of serious accessibility violations", async ({ page }) => {
    await page.goto("/research/reports");
    await expect(page.getByRole("heading", { name: /研究报告台账/ })).toBeVisible();
    const results = await new AxeBuilder({ page })
      .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"])
      .analyze();
    const blocking = results.violations.filter(
      (violation) => violation.impact === "serious" || violation.impact === "critical",
    );
    expect(blocking.map((v) => `${v.id}: ${v.help}`)).toEqual([]);
  });
});
