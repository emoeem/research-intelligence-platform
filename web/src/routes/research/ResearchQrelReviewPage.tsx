import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { translateUi } from "../../i18n";
import { useApi } from "../../lib/hooks";
import {
  apiGet,
  createQrelReviewBatch,
  submitQrelReviewJudgment,
  type QrelReviewBatchDetail,
  type QrelReviewIndex,
  type RetrievalEvaluationReport,
} from "../../lib/api";
import { EmptyPanel, ErrorPanel, PageHeader, SkeletonPanel } from "../../components/ui";

const GRADE_LABELS = [
  "0 — 无关",
  "1 — 沾边，不足以回答查询",
  "2 — 相关，但不是精确匹配",
  "3 — 直接命中查询意图",
];

const AUTOMATED_METRICS: Array<{
  key: keyof RetrievalEvaluationReport["metrics"];
  label: string;
  format: "ratio" | "score" | "count";
}> = [
  { key: "recall@5", label: "Recall@5", format: "ratio" },
  { key: "recall@10", label: "Recall@10", format: "ratio" },
  { key: "precision@5", label: "Precision@5", format: "ratio" },
  { key: "precision@10", label: "Precision@10", format: "ratio" },
  { key: "mrr", label: "MRR", format: "score" },
  { key: "ndcg@10", label: "nDCG@10", format: "score" },
  { key: "no_result_rate", label: "无结果率", format: "ratio" },
  { key: "candidate_leakage_rate", label: "候选泄漏率", format: "ratio" },
  { key: "source_coverage_avg", label: "平均来源覆盖数", format: "count" },
];

function formatMetric(value: number, format: "ratio" | "score" | "count"): string {
  if (format === "ratio") return `${(value * 100).toFixed(1)}%`;
  if (format === "count") return value.toFixed(2);
  return value.toFixed(4);
}

export function ResearchQrelReviewPage() {
  const [batchId, setBatchId] = useState("");
  const [selectedBatch, setSelectedBatch] = useState("");
  const [grades, setGrades] = useState<Record<string, number>>({});
  const [notes, setNotes] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const queryClient = useQueryClient();
  const index = useApi<QrelReviewIndex>("/api/qrel-review");
  const evaluation = useApi<RetrievalEvaluationReport>("/api/retrieval-evaluation");
  const detailPath = selectedBatch
    ? `/api/qrel-review/batches/${encodeURIComponent(selectedBatch)}`
    : null;
  const detail = useApi<QrelReviewBatchDetail>(detailPath, {
    fetcher: (path, signal) => apiGet(path, { signal }),
  });

  async function createBatch() {
    setBusy("create");
    setActionError(null);
    setMessage(null);
    try {
      const created = await createQrelReviewBatch(batchId.trim());
      setSelectedBatch(created.batch_id);
      setGrades({});
      setNotes({});
      await queryClient.invalidateQueries({ queryKey: ["api", "/api/qrel-review"] });
      setMessage(translateUi("已建立只读来源快照；没有自动生成任何等级。"));
    } catch (error) {
      setActionError(error instanceof Error ? error.message : translateUi("建立批次失败"));
    } finally {
      setBusy(null);
    }
  }

  async function saveJudgment(taskKey: string) {
    const grade = grades[taskKey];
    if (grade === undefined) return;
    setBusy(taskKey);
    setActionError(null);
    setMessage(null);
    try {
      await submitQrelReviewJudgment(selectedBatch, {
        task_key: taskKey,
        grade,
        notes: notes[taskKey] ?? "",
      });
      if (detailPath) {
        await queryClient.invalidateQueries({ queryKey: ["api", detailPath] });
      }
      setMessage(translateUi("人工判断已保存并记录版本、时间和来源快照。"));
    } catch (error) {
      setActionError(error instanceof Error ? error.message : translateUi("保存判断失败"));
    } finally {
      setBusy(null);
    }
  }

  const batch = detail.data?.batch;
  const metrics = detail.data?.metrics;
  const automatedReport = evaluation.data?.available ? evaluation.data : null;

  return (
    <div className="space-y-4" data-testid="qrel-review-page">
      <PageHeader title={translateUi("检索相关性人工评审")} />
      <section
        aria-labelledby="qrel-review-boundary"
        className="rounded-surface border border-edge bg-base-200/40 p-3 text-sm"
      >
        <h2 id="qrel-review-boundary" className="font-semibold">
          {translateUi("评审边界")}
        </h2>
        <p className="mt-1 text-muted">
          {translateUi(
            "仅接受人工明确选择的 0–3 等级；AI 建议不会显示或导入。每个批次固定来源快照，最多 50 条可评结果；全部可评结果完成前不计算指标。",
          )}
        </p>
        <p className="mt-1 text-muted">
          {translateUi(
            "此页面只用于可选的人工真值评审，不会运行自动评估。自动化评估不需要人工评审者 API key；AI 评估结果必须单独标记，不能冒充人工真值。",
          )}
        </p>
        <p className="mt-1 text-muted">
          {translateUi("M4 Batch 001 的抽样验收豁免保持关闭；此页面不能重开该批次。")}
        </p>
      </section>

      {evaluation.loading ? <SkeletonPanel lines={4} /> : null}
      {evaluation.error !== null ? (
        <ErrorPanel error={evaluation.error} onRetry={evaluation.retry} />
      ) : null}
      {automatedReport ? (
        <section
          aria-labelledby="retrieval-evaluation-heading"
          className="rounded-surface border border-edge bg-base-100 p-4"
          data-testid="automated-retrieval-evaluation"
        >
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div>
              <h2 id="retrieval-evaluation-heading" className="font-semibold">
                {translateUi("AI 辅助检索评估（历史快照）")}
              </h2>
              <p className="mt-1 text-sm text-muted">
                {translateUi(
                  "这是固定检索快照上的自动化表征，不代表当前实时排序，也不是人工真值或 Accuracy 结论。",
                )}
              </p>
            </div>
            <span className="badge badge-warning">{translateUi("非人工真值")}</span>
          </div>
          <dl className="mt-3 grid gap-2 text-sm sm:grid-cols-2">
            <div>
              <dt className="text-muted">{translateUi("来源快照")}</dt>
              <dd className="break-all font-mono">{automatedReport.source_file}</dd>
            </div>
            <div>
              <dt className="text-muted">{translateUi("已标注查询 / 结果行")}</dt>
              <dd>
                {automatedReport.queries_labeled} / {automatedReport.labeled_row_count}
              </dd>
            </div>
            <div className="sm:col-span-2">
              <dt className="text-muted">{translateUi("快照 SHA-256")}</dt>
              <dd className="break-all font-mono text-xs">
                {automatedReport.source_snapshot_sha256}
              </dd>
            </div>
          </dl>
          <table className="table table-sm mt-4 w-full">
            <caption className="sr-only">{translateUi("AI 辅助检索评估指标")}</caption>
            <thead>
              <tr>
                <th scope="col">{translateUi("指标")}</th>
                <th scope="col" className="text-right">
                  {translateUi("结果")}
                </th>
              </tr>
            </thead>
            <tbody>
              {AUTOMATED_METRICS.map(({ key, label, format }) => (
                <tr key={key}>
                  <th scope="row" className="font-normal">
                    {translateUi(label)}
                  </th>
                  <td className="text-right font-mono">
                    {formatMetric(automatedReport.metrics[key], format)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      ) : null}

      {index.loading ? <SkeletonPanel lines={2} /> : null}
      {index.error !== null ? <ErrorPanel error={index.error} onRetry={index.retry} /> : null}
      {index.data ? (
        <section aria-labelledby="qrel-batch-heading" className="space-y-3">
          <h2 id="qrel-batch-heading" className="font-semibold">
            {translateUi("新评审批次")}
          </h2>
          <div className="flex flex-wrap items-end gap-3">
            <label className="form-control min-w-64">
              <span className="label-text">{translateUi("新批次 ID（p5-qrel-*）")}</span>
              <input
                className="input input-bordered input-sm"
                value={batchId}
                onChange={(event) => setBatchId(event.target.value)}
                placeholder="p5-qrel-approved-sample-01"
                aria-describedby="qrel-batch-help"
              />
            </label>
            <button
              type="button"
              className="btn btn-sm btn-primary"
              disabled={
                busy !== null ||
                !index.data.source_configured ||
                !/^p5-qrel-[A-Za-z0-9._-]{1,80}$/.test(batchId.trim())
              }
              onClick={() => void createBatch()}
            >
              {translateUi("载入配置的未标注快照")}
            </button>
          </div>
          <p id="qrel-batch-help" className="text-xs text-muted">
            {index.data.source_configured
              ? translateUi(
                  "来源由服务端 RP_QREL_TASK_FILE 配置；大于 50 条必须另选已批准的小样本。",
                )
              : translateUi("服务端尚未配置 RP_QREL_TASK_FILE；请先设置未标注的任务快照。")}
          </p>
          {index.data.batches.length > 0 ? (
            <label className="form-control max-w-lg">
              <span className="label-text">{translateUi("打开现有批次")}</span>
              <select
                className="select select-bordered select-sm"
                value={selectedBatch}
                onChange={(event) => {
                  setSelectedBatch(event.target.value);
                  setGrades({});
                  setNotes({});
                }}
              >
                <option value="">{translateUi("选择批次")}</option>
                {index.data.batches.map((item) => (
                  <option key={item.batch_id} value={item.batch_id}>
                    {item.batch_id}
                  </option>
                ))}
              </select>
            </label>
          ) : (
            <EmptyPanel text={translateUi("尚无独立 P5 评审批次。")} />
          )}
        </section>
      ) : null}

      {message ? (
        <p role="status" className="text-sm text-success">
          {message}
        </p>
      ) : null}
      {actionError ? (
        <p role="alert" className="text-sm text-error">
          {actionError}
        </p>
      ) : null}
      {detail.loading ? <SkeletonPanel lines={5} /> : null}
      {detail.error !== null ? <ErrorPanel error={detail.error} onRetry={detail.retry} /> : null}

      {batch && detail.data ? (
        <section aria-labelledby="qrel-items-heading" className="space-y-4">
          <header className="rounded-surface border border-edge bg-base-100 p-3">
            <h2 id="qrel-items-heading" className="font-semibold">
              {batch.batch_id} · {detail.data.judged_count}/{batch.gradeable_count}{" "}
              {translateUi("已评")}
            </h2>
            <p className="mt-1 break-all font-mono text-xs text-muted">
              {translateUi("来源 SHA-256")}: {batch.source_snapshot_sha256}
            </p>
            <p className="mt-3 text-sm text-muted">
              {translateUi("当前认证评审者")}: {index.data?.reviewer ?? translateUi("未知")}
            </p>
            {!index.data?.human_review_enabled ? (
              <p role="status" className="mt-1 text-sm text-warning">
                {translateUi(
                  "当前身份未获准提交人工等级；此限制只影响可选人工评审，不影响自动化评估。",
                )}
              </p>
            ) : null}
          </header>

          {detail.data.items.map((item) => (
            <article
              key={item.task_key}
              className="rounded-surface border border-edge bg-base-100 p-4"
              data-testid="qrel-review-item"
            >
              <h3 className="font-medium">
                {item.query_id} · {translateUi("查询")}: {item.query}
              </h3>
              <p className="mt-1 text-sm">
                #{item.rank} · {item.title ?? item.doc_id ?? translateUi("无结果")}
              </p>
              {item.doc_id ? (
                <p className="mt-1 break-all text-xs text-muted">
                  {item.doc_id} · {item.source_system ?? ""}
                </p>
              ) : null}
              {item.deep_link ? (
                <a
                  className="link link-primary mt-1 inline-block text-xs"
                  href={item.deep_link}
                  target="_blank"
                  rel="noreferrer"
                >
                  {translateUi("查看来源")}
                </a>
              ) : null}
              {item.rank === 0 ? (
                <p className="mt-3 text-sm text-muted">{translateUi("无结果探针，不需要等级。")}</p>
              ) : (
                <>
                  <fieldset className="mt-3">
                    <legend className="mb-2 text-sm font-medium">
                      {translateUi("请选择人工相关性等级")}
                    </legend>
                    <div className="flex flex-wrap gap-3">
                      {GRADE_LABELS.map((label, grade) => (
                        <label key={grade} className="flex items-center gap-2 text-sm">
                          <input
                            type="radio"
                            name={`grade-${item.task_key}`}
                            value={grade}
                            checked={(grades[item.task_key] ?? item.judgment?.grade) === grade}
                            onChange={() =>
                              setGrades((current) => ({ ...current, [item.task_key]: grade }))
                            }
                          />
                          {label}
                        </label>
                      ))}
                    </div>
                  </fieldset>
                  <label className="form-control mt-3">
                    <span className="label-text">{translateUi("判断理由（可选）")}</span>
                    <textarea
                      className="textarea textarea-bordered textarea-sm"
                      value={notes[item.task_key] ?? item.judgment?.notes ?? ""}
                      onChange={(event) =>
                        setNotes((current) => ({ ...current, [item.task_key]: event.target.value }))
                      }
                      maxLength={512}
                    />
                  </label>
                  <button
                    type="button"
                    className="btn btn-sm btn-outline mt-3"
                    disabled={
                      busy !== null ||
                      !index.data?.human_review_enabled ||
                      (grades[item.task_key] ?? item.judgment?.grade) === undefined
                    }
                    onClick={() => void saveJudgment(item.task_key)}
                    aria-label={`${translateUi("保存判断")} ${item.query_id} rank ${item.rank}`}
                  >
                    {busy === item.task_key
                      ? translateUi("保存中…")
                      : item.judgment
                        ? translateUi("追加修订")
                        : translateUi("保存人工判断")}
                  </button>
                  {item.judgment ? (
                    <p className="mt-2 text-xs text-muted">
                      {translateUi("最近版本")}: {item.judgment.revision} ·{" "}
                      {item.judgment.annotator} · {item.judgment.judged_at}
                    </p>
                  ) : null}
                </>
              )}
            </article>
          ))}

          {detail.data.complete && metrics ? (
            <section
              aria-labelledby="qrel-metrics-heading"
              className="rounded-surface border border-success p-4"
            >
              <h2 id="qrel-metrics-heading" className="font-semibold">
                {translateUi("完整人工判断指标")}
              </h2>
              <p className="text-xs text-muted">
                {translateUi("人工 Ground Truth")} · SHA-256: {String(metrics.labeled_sha256 ?? "")}
              </p>
              <dl className="mt-3 grid gap-2 sm:grid-cols-3">
                {["recall@5", "recall@10", "precision@5", "precision@10", "mrr", "ndcg@10"].map(
                  (key) => (
                    <div key={key}>
                      <dt className="text-xs text-muted">{key}</dt>
                      <dd className="font-mono">{String(metrics[key] ?? "—")}</dd>
                    </div>
                  ),
                )}
              </dl>
            </section>
          ) : (
            <p role="status" className="text-sm text-muted">
              {translateUi("指标保持未计算，直到所有可评结果均有人工等级。")}
            </p>
          )}
        </section>
      ) : null}
    </div>
  );
}
