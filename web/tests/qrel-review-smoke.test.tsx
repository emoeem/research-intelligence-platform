import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ResearchQrelReviewPage } from "../src/routes/research/ResearchQrelReviewPage";

const BATCH_ID = "p5-qrel-approved-test";

let judged = false;
let requests: Array<{ url: string; method: string; body: Record<string, unknown> | null }> = [];

beforeEach(() => {
  judged = false;
  requests = [];
  window.history.pushState({}, "", "/research/qrel-review");
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : null;
      requests.push({ url, method, body });
      if (url.endsWith("/api/retrieval-evaluation")) {
        return new Response(
          JSON.stringify({
            available: true,
            evaluation_mode: "ai-assisted-characterization",
            human_ground_truth_claim: false,
            source_file: "retrieval-qrel-labeled-fixture.jsonl",
            source_snapshot_sha256: "b".repeat(64),
            labeled_row_count: 301,
            queries_labeled: 42,
            metrics: {
              no_result_rate: 0.0455,
              "recall@5": 0.8017,
              "recall@10": 1,
              "precision@5": 0.7929,
              "precision@10": 0.7109,
              mrr: 0.9286,
              "ndcg@10": 0.9287,
              candidate_leakage_rate: 0,
              source_coverage_avg: 2.19,
            },
          }),
          { status: 200 },
        );
      }
      if (method === "POST" && url.endsWith("/api/qrel-review/batches")) {
        return new Response(JSON.stringify({ batch_id: BATCH_ID }), { status: 201 });
      }
      if (method === "POST" && url.endsWith("/judgments")) {
        judged = true;
        return new Response(
          JSON.stringify({
            grade: 3,
            annotator: "reviewer-1",
            authenticated_caller: "reviewer-1",
            judged_at: "2026-12-01T02:00:00Z",
            revision: 1,
            source_snapshot_sha256: "a".repeat(64),
            judgment_source: "human-explicit",
            notes: "",
          }),
          { status: 201 },
        );
      }
      if (url.includes(`/api/qrel-review/batches/${BATCH_ID}`)) {
        return new Response(
          JSON.stringify({
            batch: {
              batch_id: BATCH_ID,
              source_snapshot_sha256: "a".repeat(64),
              source_file: "retrieval-qrel-task-approved-sample.jsonl",
              created_at: "2026-12-01T01:00:00Z",
              task_count: 1,
              gradeable_count: 1,
            },
            items: [
              {
                task_key: "q1:1",
                query_id: "q1",
                query: "fixture query",
                rank: 1,
                doc_id: "doc-1",
                title: "Fixture result",
                source_system: "fixture",
                judgment: judged
                  ? {
                      grade: 3,
                      annotator: "reviewer-1",
                      authenticated_caller: "reviewer-1",
                      judged_at: "2026-12-01T02:00:00Z",
                      revision: 1,
                      source_snapshot_sha256: "a".repeat(64),
                      judgment_source: "human-explicit",
                      notes: "",
                    }
                  : null,
              },
            ],
            judged_count: judged ? 1 : 0,
            complete: judged,
            metrics: judged ? { human_ground_truth_claim: true, "ndcg@10": 1 } : null,
            reviewer: "reviewer-1",
            human_review_enabled: true,
          }),
          { status: 200 },
        );
      }
      if (url.endsWith("/api/qrel-review")) {
        return new Response(
          JSON.stringify({
            available: true,
            source_configured: true,
            reviewer: "reviewer-1",
            human_review_enabled: true,
            batches: [],
          }),
          { status: 200 },
        );
      }
      return new Response(JSON.stringify({}), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  document.body.innerHTML = "";
});

describe("P5 human qrel review", () => {
  it("requires an explicit accessible grade and withholds metrics until complete", async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={client}>
        <ResearchQrelReviewPage />
      </QueryClientProvider>,
    );
    const automaticReport = await screen.findByTestId("automated-retrieval-evaluation");
    expect(automaticReport.textContent).toContain("AI 辅助检索评估（历史快照）");
    expect(automaticReport.textContent).toContain("非人工真值");
    expect(automaticReport.textContent).toContain("0.9286");
    expect(automaticReport.textContent).toContain("b".repeat(64));
    expect(
      screen.getByText(
        "此页面只用于可选的人工真值评审，不会运行自动评估。自动化评估不需要人工评审者 API key；AI 评估结果必须单独标记，不能冒充人工真值。",
      ),
    ).toBeTruthy();
    const batchInput = await screen.findByPlaceholderText("p5-qrel-approved-sample-01");
    const createButton = screen.getByRole("button", { name: "载入配置的未标注快照" });
    expect((createButton as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(batchInput, { target: { value: BATCH_ID } });
    expect((createButton as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(createButton);

    await waitFor(() =>
      expect(
        requests.some(
          (item) => item.method === "POST" && item.url.endsWith("/api/qrel-review/batches"),
        ),
      ).toBe(true),
    );
    expect(await screen.findByText(/Fixture result/)).toBeTruthy();
    expect(screen.getByRole("group", { name: "请选择人工相关性等级" })).toBeTruthy();
    expect(screen.getAllByRole("radio")).toHaveLength(4);
    expect(screen.queryByText("完整人工判断指标")).toBeNull();
    expect(requests.some((item) => item.method === "POST" && item.url.endsWith("/judgments"))).toBe(
      false,
    );

    fireEvent.click(screen.getByRole("radio", { name: "3 — 直接命中查询意图" }));
    fireEvent.click(screen.getByRole("button", { name: "保存判断 q1 rank 1" }));

    await waitFor(() => expect(judged).toBe(true));
    expect(await screen.findByText("完整人工判断指标")).toBeTruthy();
    const judgmentRequest = requests.find(
      (item) => item.method === "POST" && item.url.endsWith("/judgments"),
    );
    expect(judgmentRequest?.body).toMatchObject({
      task_key: "q1:1",
      grade: 3,
    });
    expect(judgmentRequest?.body).not.toHaveProperty("annotator");
    expect(judgmentRequest?.body).not.toHaveProperty("authenticated_caller");
    expect(judgmentRequest?.body).not.toHaveProperty("ai_suggested_grade");
  });
});
