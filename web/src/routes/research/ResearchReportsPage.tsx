/** 研究报告台账页（P6）：/api/research/reports + /api/research/report-tasks。
 *
 *  存在理由：研究链路的终点是报告（task → 计划 → 执行 → 证据 → 报告）。
 *  此前 `reports` 表里有真实数据、`research_tasks` 也记了 report_count，但
 *  平台没有任何读面——用户能看任务、能派发计划，却看不见任何一份报告，
 *  链路在最后一跳断掉。
 *
 *  两条界面纪律：
 *  1. 列表**不**请求正文。全量 `report_ir` 是兆级，台账只需要回答「有哪些
 *     报告、多大、什么时候落的」。正文按选中项单独读。
 *  2. 报告正文是**运行期产物**，不是平台断言。页面照原样渲染 IR，不解析
 *     `rtis://` 引用、不重算结论、不给任何「已验证」徽章。 */

import { useState } from "react";
import { Link } from "react-router";
import { useApi } from "../../lib/hooks";
import { EmptyPanel, ErrorPanel, PageHeader, SkeletonPanel } from "../../components/ui";
import { translateUi } from "../../i18n";
import { formatDateTime } from "../../lib/format";

/** 单条台账行（`rp-report list` 摘要，不含 report_ir）。 */
export interface ResearchReportRow {
  report_id: string;
  task_id: string;
  created_at: string;
  title?: string | null;
  tag?: string | null;
  schema?: string | null;
  finding_count?: number | null;
  format_exports?: string[];
}

export interface ResearchReportList {
  available?: boolean;
  source_system?: string;
  limit?: number;
  returned?: number;
  workspace_id?: string | null;
  task_id?: string;
  total?: number;
  items?: ResearchReportRow[];
}

/** 单份报告（`rp-report show`，含 report_ir 与导出台账）。 */
export interface ResearchReportDetail {
  available?: boolean;
  report_id: string;
  task_id: string;
  created_at: string;
  format_exports?: Record<string, unknown>;
  report_ir?: {
    [key: string]: unknown;
    properties?: {
      rip?: {
        evidence_refs?: unknown;
      };
    };
  };
}

export interface ReportEvidenceReference {
  evidence_id: string;
  artifact_id: string;
  tool_run_id: string;
  trace_id: string;
  uri: string;
  content_hash: string;
  evidence_type: string;
  item_id: string;
}

export interface ReportAssessmentDimension {
  status: string;
  score?: number | null;
  reason?: string;
  validation_error?: string | null;
  missing_inputs?: string[];
}

export interface ResearchReportEvaluation {
  available?: boolean;
  report_id: string;
  evaluation_status: string;
  assessment: {
    overall_status: string;
    dimensions: Record<string, ReportAssessmentDimension>;
    policy?: {
      ai_only_accuracy_can_pass?: boolean;
      citation_presence_is_not_entailment?: boolean;
      missing_inputs_remain_unassessed?: boolean;
    };
  };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isReportEvidenceReference(value: unknown): value is ReportEvidenceReference {
  return (
    isRecord(value) &&
    [
      "evidence_id",
      "artifact_id",
      "tool_run_id",
      "trace_id",
      "uri",
      "content_hash",
      "evidence_type",
      "item_id",
    ].every((key) => typeof value[key] === "string")
  );
}

export interface ResearchReportTaskRow {
  task_id: string;
  workspace_id: string;
  report_count: number;
  latest_report_id?: string | null;
  first_seen_at: string;
  last_seen_at: string;
}

export interface ResearchReportTaskList {
  available?: boolean;
  limit?: number;
  returned?: number;
  items?: ResearchReportTaskRow[];
}

const LIMIT = 50;

export function ResearchReportsPage() {
  const [selected, setSelected] = useState<string>("");
  const [taskFilter, setTaskFilter] = useState<string>("");

  const query = new URLSearchParams({ limit: String(LIMIT) });
  if (taskFilter.trim() !== "") {
    query.set("task_id", taskFilter.trim());
  }
  const list = useApi<ResearchReportList>(`/api/research/reports?${query.toString()}`);
  const tasks = useApi<ResearchReportTaskList>("/api/research/report-tasks?limit=50");
  const detail = useApi<ResearchReportDetail>(
    selected === "" ? null : `/api/research/reports/${encodeURIComponent(selected)}`,
  );
  const evaluation = useApi<ResearchReportEvaluation>(
    selected === "" ? null : `/api/research/reports/${encodeURIComponent(selected)}/evaluation`,
  );

  const rows = list.data?.items ?? [];
  const taskRows = tasks.data?.items ?? [];
  const rawEvidenceRefs = detail.data?.report_ir?.properties?.rip?.evidence_refs;
  const evidenceRefs = Array.isArray(rawEvidenceRefs)
    ? rawEvidenceRefs.filter(isReportEvidenceReference)
    : [];

  return (
    <div>
      <PageHeader title={translateUi("研究报告台账")} />
      <p className="mb-4 text-sm text-muted" data-testid="reports-scope-note">
        {translateUi(
          "台账只列摘要；正文按选中项单独回读。报告是运行期产物，本页不解析 rtis:// 引用、不重算结论、不给已验证徽章。",
        )}
      </p>

      <div className="mb-4 flex flex-wrap items-end gap-3">
        <label className="flex flex-col gap-1 text-xs text-muted">
          {translateUi("按任务过滤（留空为最近全部）")}
          <input
            className="min-w-[22rem] rounded-surface border border-line bg-surface px-2 py-1 text-sm text-body"
            data-testid="reports-task-filter"
            value={taskFilter}
            onChange={(event) => setTaskFilter(event.target.value)}
            placeholder="task-…"
          />
        </label>
        <span className="text-xs text-muted" data-testid="reports-count">
          {translateUi(`共 ${rows.length} 份`)}
        </span>
      </div>

      {list.loading ? (
        <SkeletonPanel lines={6} />
      ) : list.error !== null ? (
        <ErrorPanel error={list.error} onRetry={list.retry} />
      ) : rows.length === 0 ? (
        <EmptyPanel
          text={translateUi(
            "这个过滤条件下没有已落库的报告。报告由研究任务执行后写入；平台不会为了填满表格而生成占位报告。",
          )}
        />
      ) : (
        <div
          className="mb-6 overflow-x-auto rounded-surface border border-line"
          data-testid="reports-list"
        >
          <table className="w-full text-left text-sm">
            <thead className="bg-surface text-xs uppercase text-muted">
              <tr>
                <th className="px-3 py-2">{translateUi("报告")}</th>
                <th className="px-3 py-2">{translateUi("任务")}</th>
                <th className="px-3 py-2">{translateUi("标题")}</th>
                <th className="px-3 py-2">{translateUi("发现数")}</th>
                <th className="px-3 py-2">{translateUi("落库时间")}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr
                  key={row.report_id}
                  className={
                    row.report_id === selected
                      ? "cursor-pointer border-t border-line bg-elevated"
                      : "cursor-pointer border-t border-line"
                  }
                  data-testid={`report-row-${row.report_id}`}
                  onClick={() => setSelected(row.report_id)}
                >
                  <td className="px-3 py-2 font-mono text-xs">{row.report_id}</td>
                  <td className="px-3 py-2 font-mono text-xs">{row.task_id}</td>
                  <td className="px-3 py-2">{row.title ?? "—"}</td>
                  <td className="px-3 py-2">{row.finding_count ?? "—"}</td>
                  <td className="px-3 py-2 text-xs text-muted">{formatDateTime(row.created_at)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {selected !== "" ? (
        <section
          className="mb-6 rounded-surface border border-line p-4"
          data-testid="report-detail"
        >
          <h2 className="mb-2 text-sm font-semibold text-body">
            {translateUi("报告正文")}
            <span className="ml-2 font-mono text-xs text-muted">{selected}</span>
          </h2>
          {detail.loading ? (
            <SkeletonPanel lines={5} />
          ) : detail.error !== null ? (
            <ErrorPanel error={detail.error} onRetry={detail.retry} />
          ) : (
            <>
              <p className="mb-2 text-xs text-muted" data-testid="report-detail-meta">
                {translateUi(
                  `任务 ${detail.data?.task_id ?? "—"} · 落库 ${formatDateTime(detail.data?.created_at)} · 导出台账 ${
                    Object.keys(detail.data?.format_exports ?? {}).length
                  } 项`,
                )}
              </p>
              {evidenceRefs.length > 0 ? (
                <section className="mb-3" data-testid="report-evidence-references">
                  <h3 className="mb-2 text-xs font-semibold text-body">
                    {translateUi("证据引用")}
                  </h3>
                  <ul className="space-y-2">
                    {evidenceRefs.map((reference) => (
                      <li
                        key={reference.evidence_id}
                        className="rounded-surface border border-line p-2 text-xs"
                      >
                        <Link
                          className="font-mono text-primary underline"
                          to={`/research/evidence/${encodeURIComponent(reference.evidence_id)}`}
                        >
                          {reference.evidence_id}
                        </Link>
                        <span className="ml-2 text-muted">
                          {reference.evidence_type} · {reference.item_id}
                        </span>
                        <div className="mt-1 break-all font-mono text-muted">
                          SHA256 {reference.content_hash}
                        </div>
                      </li>
                    ))}
                  </ul>
                </section>
              ) : null}
              <pre
                className="max-h-[32rem] overflow-auto rounded-surface border border-line bg-canvas p-3 text-xs"
                data-testid="report-detail-ir"
              >
                {JSON.stringify(detail.data?.report_ir ?? {}, null, 2)}
              </pre>
            </>
          )}
        </section>
      ) : null}

      {selected !== "" ? (
        <section
          className="mb-6 rounded-surface border border-line p-4"
          data-testid="report-evaluation"
        >
          <h2 className="mb-2 text-sm font-semibold text-body">
            {translateUi("报告完整性评估")}
            <span className="ml-2 text-xs text-muted" data-testid="report-evaluation-status">
              {evaluation.data?.evaluation_status ?? "—"}
            </span>
          </h2>
          <p className="mb-3 text-xs text-muted">
            {translateUi(
              "自动检查结构与已具备的输入；Accuracy、Source Quality 与 Reproducibility 缺少权威输入时保持 INCOMPLETE，不代表报告质量通过。",
            )}
          </p>
          {evaluation.loading ? (
            <SkeletonPanel lines={4} />
          ) : evaluation.error !== null ? (
            <ErrorPanel error={evaluation.error} onRetry={evaluation.retry} />
          ) : (
            <div className="grid gap-3 md:grid-cols-2">
              {Object.entries(evaluation.data?.assessment.dimensions ?? {}).map(
                ([name, dimension]) => (
                  <article
                    key={name}
                    className="rounded-surface border border-line p-3"
                    data-testid={`report-evaluation-${name}`}
                  >
                    <div className="flex items-center justify-between gap-3 text-sm">
                      <span className="font-medium">{name}</span>
                      <span className="font-mono text-xs">{dimension.status}</span>
                    </div>
                    <p className="mt-1 text-xs text-muted">
                      {dimension.score == null
                        ? translateUi("未评分")
                        : translateUi(`分数 ${dimension.score}`)}
                    </p>
                    {dimension.reason ? (
                      <p className="mt-2 text-xs text-muted">{dimension.reason}</p>
                    ) : null}
                    {dimension.validation_error ? (
                      <p className="mt-2 break-all text-xs text-error">
                        {dimension.validation_error}
                      </p>
                    ) : null}
                    {dimension.missing_inputs?.length ? (
                      <ul className="mt-2 list-inside list-disc text-xs text-muted">
                        {dimension.missing_inputs.map((input) => (
                          <li key={input}>{input}</li>
                        ))}
                      </ul>
                    ) : null}
                  </article>
                ),
              )}
            </div>
          )}
        </section>
      ) : null}

      <section data-testid="report-tasks">
        <h2 className="mb-2 text-sm font-semibold text-body">{translateUi("研究任务台账")}</h2>
        {tasks.loading ? (
          <SkeletonPanel lines={4} />
        ) : tasks.error !== null ? (
          <ErrorPanel error={tasks.error} onRetry={tasks.retry} />
        ) : taskRows.length === 0 ? (
          <EmptyPanel text={translateUi("暂无研究任务台账。")} />
        ) : (
          <div className="overflow-x-auto rounded-surface border border-line">
            <table className="w-full text-left text-sm">
              <thead className="bg-surface text-xs uppercase text-muted">
                <tr>
                  <th className="px-3 py-2">{translateUi("任务")}</th>
                  <th className="px-3 py-2">{translateUi("工作区")}</th>
                  <th className="px-3 py-2">{translateUi("报告数")}</th>
                  <th className="px-3 py-2">{translateUi("最近报告")}</th>
                  <th className="px-3 py-2">{translateUi("最近活动")}</th>
                </tr>
              </thead>
              <tbody>
                {taskRows.map((row) => (
                  <tr key={row.task_id} className="border-t border-line">
                    <td className="px-3 py-2 font-mono text-xs">{row.task_id}</td>
                    <td className="px-3 py-2 font-mono text-xs">{row.workspace_id}</td>
                    <td className="px-3 py-2">{row.report_count}</td>
                    <td className="px-3 py-2 font-mono text-xs">{row.latest_report_id ?? "—"}</td>
                    <td className="px-3 py-2 text-xs text-muted">
                      {formatDateTime(row.last_seen_at)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
}
