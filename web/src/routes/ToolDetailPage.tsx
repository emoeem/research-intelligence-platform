import { translateUi } from "../i18n";
import { useState } from "react";
import { Link, useParams } from "react-router";
import { useApi } from "../lib/hooks";
import { apiSend } from "../lib/api";
import { ErrorPanel, PageHeader, SkeletonPanel } from "../components/ui";
import { formatDateTime } from "../lib/format";
import { RUN_STATUS_TONES } from "./research/shared";

/** 工具详情：目录/Schema/版本只读展示；T0 + network:none + no-secrets
 *  工具可通过已存在的 rp-tool → rp-mcp → Tool Engine 通道进行受限试运行。
 *  网络工具和更高权限工具不从通用浏览器入口派发。 */

interface ToolFull {
  tool_id: string;
  name: string;
  kind?: string | null;
  lifecycle?: string | null;
  governance?: string | null;
  install_state?: string | null;
  health_state?: string | null;
  permission_level?: string | null;
  input_schema?: string | null;
  output_schema?: string | null;
  timeout_s?: number | null;
  binary_ref?: string | null;
  source_system?: string | null;
  source_pk?: string | null;
  created_at?: string | null;
  updated_at?: string | null;
  schema_version?: number | null;
}

interface ToolVersionRow {
  tv_id: number;
  tool_id: string;
  version: string;
  status?: string | null;
  provenance?: unknown;
  content_hash?: string | null;
  validated_at?: string | null;
  created_at?: string | null;
}

interface ToolDetailData {
  available?: boolean;
  source?: string;
  tool?: ToolFull;
  input_schema?: unknown;
  output_schema?: unknown;
  versions?: ToolVersionRow[];
}

interface ToolRunResult {
  run_id: string;
  tool_id: string;
  status: string;
  summary?: string;
  result?: unknown;
  error?: unknown;
  evidence_id?: string | null;
  artifact_id?: string | null;
  requested_by?: string | null;
  execution_policy?: {
    permission_level: string;
    network: string;
    secrets: string;
    dispatch: string;
  };
}

const LIFECYCLE_BADGE: Record<string, string> = {
  REGISTERED: "badge-info",
  VALIDATED: "badge-primary",
  ENABLED: "badge-success",
  DISABLED: "badge-warning",
  DEPRECATED: "badge-error",
};

const GOVERNANCE_BADGE: Record<string, string> = {
  ACTIVE: "badge-success",
  QUARANTINED: "badge-warning",
  REJECTED: "badge-error",
  ARCHIVED: "badge-ghost",
};

function MetaRow({ label, value }: { label: string; value: string | null | undefined }) {
  if (value === null || value === undefined || value === "") return null;
  return (
    <div className="flex gap-2 text-xs">
      <span className="w-24 shrink-0 text-muted">{label}</span>
      <span className="min-w-0 flex-1 break-all">{value}</span>
    </div>
  );
}

function SchemaBlock({ title, schema }: { title: string; schema: unknown }) {
  return (
    <section className="rounded-surface border border-edge bg-base-100 p-4">
      <h2 className="text-sm font-semibold">{title}</h2>
      {schema === null || schema === undefined ? (
        <p className="mt-2 text-xs text-muted">
          该工具未登记 Schema（M 期盘点面记录，Phase 1 契约登记后此处显示真实 JSON Schema）。
        </p>
      ) : (
        <pre
          aria-label={`${title} 原始 JSON`}
          className="mt-2 max-h-96 overflow-auto whitespace-pre-wrap rounded-control bg-base-200 p-3 text-[11px] leading-4"
        >
          {JSON.stringify(schema, null, 2)}
        </pre>
      )}
    </section>
  );
}

export function ToolDetailPage() {
  const { toolId } = useParams<{ toolId: string }>();
  const detail = useApi<ToolDetailData>(
    toolId ? `/api/tools?tool_id=${encodeURIComponent(toolId)}` : null,
  );
  const [inputJson, setInputJson] = useState(
    toolId === "rip.kb.keyword_search"
      ? '{\n  "keyword": "nmap",\n  "per_group_limit": 5\n}'
      : "{}",
  );
  const [running, setRunning] = useState(false);
  const [runError, setRunError] = useState<string | null>(null);
  const [runResult, setRunResult] = useState<ToolRunResult | null>(null);

  const submitToolRun = async () => {
    if (!toolId || running) return;
    let input: unknown;
    try {
      input = JSON.parse(inputJson);
    } catch (error) {
      setRunError(error instanceof Error ? `JSON 格式错误：${error.message}` : "JSON 格式错误");
      return;
    }
    if (!input || typeof input !== "object" || Array.isArray(input)) {
      setRunError("Input 必须是 JSON object。");
      return;
    }
    setRunning(true);
    setRunError(null);
    setRunResult(null);
    try {
      const result = await apiSend<ToolRunResult>("POST", "/api/tool-runs", {
        tool_id: toolId,
        input: input as Record<string, unknown>,
        workspace_id: "default",
      });
      setRunResult(result);
    } catch (error) {
      setRunError(error instanceof Error ? error.message : String(error));
    } finally {
      setRunning(false);
    }
  };

  if (!toolId) {
    return (
      <ErrorPanel error={{ status: 404, message: "缺少 tool_id" } as never} onRetry={() => {}} />
    );
  }
  if (detail.loading) {
    return (
      <div>
        <PageHeader title={translateUi("工具详情")} />
        <SkeletonPanel lines={6} />
      </div>
    );
  }
  if (detail.error !== null) {
    return (
      <div>
        <PageHeader title={translateUi("工具详情")} />
        <ErrorPanel error={detail.error} onRetry={detail.retry} />
      </div>
    );
  }
  const tool = detail.data?.tool;
  if (!tool) {
    return (
      <div>
        <PageHeader title={translateUi("工具详情")} />
        <p className="text-sm text-muted">{translateUi("条目不存在。")}</p>
      </div>
    );
  }
  const versions = detail.data?.versions ?? [];
  const canRun =
    tool.permission_level === "T0" &&
    tool.governance === "ACTIVE" &&
    (tool.lifecycle === "VALIDATED" || tool.lifecycle === "ENABLED");

  return (
    <div className="space-y-4">
      <PageHeader
        title={tool.name}
        actions={
          <div className="flex flex-wrap items-center gap-1">
            {tool.lifecycle ? (
              <span
                className={`badge badge-sm ${LIFECYCLE_BADGE[tool.lifecycle] ?? "badge-ghost"}`}
              >
                {tool.lifecycle}
              </span>
            ) : null}
            {tool.governance ? (
              <span
                className={`badge badge-sm ${GOVERNANCE_BADGE[tool.governance] ?? "badge-ghost"}`}
              >
                {tool.governance}
              </span>
            ) : null}
            {tool.permission_level ? (
              <span className="badge badge-sm badge-outline">{tool.permission_level}</span>
            ) : null}
          </div>
        }
      />

      <div className="rounded-surface border border-edge bg-base-100 p-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 className="text-sm font-semibold">{translateUi("概要")}</h2>
          <span className="text-[11px] text-muted">
            {canRun
              ? "仅开放 T0 / network:none / no-secrets 工具"
              : "当前权限或治理状态不允许从浏览器试运行"}
          </span>
        </div>
        <div className="mt-3 space-y-1">
          <MetaRow label="tool_id" value={tool.tool_id} />
          <MetaRow label="kind" value={tool.kind} />
          <MetaRow label="health" value={tool.health_state} />
          <MetaRow label="install_state" value={tool.install_state} />
          <MetaRow
            label="timeout"
            value={
              tool.timeout_s === null || tool.timeout_s === undefined ? null : `${tool.timeout_s}s`
            }
          />
          <MetaRow label="binary_ref" value={tool.binary_ref} />
          <MetaRow label="source_system" value={tool.source_system} />
          <MetaRow label="source_pk" value={tool.source_pk} />
          <MetaRow
            label={translateUi("登记时间")}
            value={tool.created_at ? formatDateTime(tool.created_at) : null}
          />
          <MetaRow
            label={translateUi("更新时间")}
            value={tool.updated_at ? formatDateTime(tool.updated_at) : null}
          />
          <MetaRow
            label="schema_version"
            value={
              tool.schema_version === null || tool.schema_version === undefined
                ? null
                : String(tool.schema_version)
            }
          />
        </div>
      </div>

      <section
        className="rounded-surface border border-edge bg-base-100 p-4"
        data-testid="tool-run-panel"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">试运行 / ToolRun</h2>
          {canRun ? (
            <span className="badge badge-sm badge-success">T0 本地无网络</span>
          ) : (
            <span className="badge badge-sm badge-warning">执行受限</span>
          )}
        </div>
        <p className="mt-1 text-xs text-muted">
          通过 rp-tool → rp-mcp → Tool Engine 执行；仅 T0、network:none、无 secrets
          的本地工具可从此处运行。 网络扫描和高权限工具必须走独立授权工作流。
        </p>
        <label className="mt-3 block text-xs font-medium" htmlFor="tool-run-input">
          Input JSON
        </label>
        <textarea
          id="tool-run-input"
          data-testid="tool-run-input"
          className="textarea textarea-bordered mt-1 min-h-36 w-full rounded-control border border-edge bg-base-200 font-mono text-xs"
          value={inputJson}
          onChange={(event) => setInputJson(event.target.value)}
          spellCheck={false}
          disabled={!canRun || running}
        />
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <button
            type="button"
            className="btn btn-sm btn-primary"
            onClick={() => void submitToolRun()}
            disabled={!canRun || running}
            data-testid="tool-run-submit"
          >
            {running ? "运行中…" : "运行工具"}
          </button>
          <span className="text-[11px] text-muted">
            Input 上限 64 KiB；超时按 Manifest 限制执行
          </span>
        </div>
        {runError ? (
          <p
            role="alert"
            className="mt-3 rounded-control border border-error/30 bg-error/5 p-2 text-xs text-error"
          >
            {runError}
          </p>
        ) : null}
        {runResult ? (
          <div
            className="mt-3 space-y-2 rounded-control border border-edge-soft p-3"
            data-testid="tool-run-result"
          >
            <div className="flex flex-wrap items-center gap-2">
              <span
                className={`badge badge-sm ${RUN_STATUS_TONES[runResult.status] ?? "badge-ghost"}`}
              >
                {runResult.status}
              </span>
              <span className="font-mono text-xs">{runResult.run_id}</span>
              <Link
                className="link link-primary text-xs"
                to={`/runs/${encodeURIComponent(runResult.run_id)}`}
              >
                查看 Run 详情
              </Link>
            </div>
            {runResult.summary ? <p className="text-xs text-muted">{runResult.summary}</p> : null}
            {runResult.evidence_id ? (
              <p className="text-xs">
                Evidence:{" "}
                <Link
                  className="link link-primary"
                  to={`/research/evidence/${encodeURIComponent(runResult.evidence_id)}`}
                >
                  {runResult.evidence_id}
                </Link>
              </p>
            ) : null}
            <pre className="max-h-96 overflow-auto whitespace-pre-wrap rounded-control bg-base-200 p-3 text-[11px] leading-4">
              {JSON.stringify(runResult.result ?? runResult.error ?? runResult, null, 2)}
            </pre>
          </div>
        ) : null}
      </section>

      <SchemaBlock title="Input Schema" schema={detail.data?.input_schema ?? null} />
      <SchemaBlock title="Output Schema" schema={detail.data?.output_schema ?? null} />

      <section className="rounded-surface border border-edge bg-base-100 p-4">
        <h2 className="text-sm font-semibold">{translateUi("tool_version 历史")}</h2>
        {versions.length === 0 ? (
          <p className="mt-2 text-xs text-muted">{translateUi("无版本记录。")}</p>
        ) : (
          <ul className="mt-2 space-y-2">
            {versions.map((version) => (
              <li key={version.tv_id} className="rounded-control border border-edge-soft p-3">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-semibold">v{version.version}</span>
                  {version.status ? (
                    <span
                      className={`badge badge-sm ${version.status === "current" ? "badge-success" : "badge-ghost"}`}
                    >
                      {version.status}
                    </span>
                  ) : null}
                  {version.validated_at ? (
                    <span className="text-[11px] text-muted">
                      验证于 {formatDateTime(version.validated_at)}
                    </span>
                  ) : null}
                  {version.created_at ? (
                    <span className="text-[11px] text-muted">
                      登记于 {formatDateTime(version.created_at)}
                    </span>
                  ) : null}
                </div>
                {version.content_hash ? (
                  <p className="mt-1 break-all text-[11px] text-muted">
                    sha: {version.content_hash}
                  </p>
                ) : null}
                {version.provenance !== null && version.provenance !== undefined ? (
                  <pre className="mt-1 max-h-40 overflow-auto whitespace-pre-wrap rounded-control bg-base-200 p-2 text-[11px] leading-4">
                    {JSON.stringify(version.provenance, null, 2)}
                  </pre>
                ) : null}
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
