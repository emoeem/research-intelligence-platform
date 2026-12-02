import { Link, useParams } from "react-router";
import { useApi } from "../../lib/hooks";
import { ErrorPanel, PageHeader, SkeletonPanel } from "../../components/ui";
import { formatDateTime } from "../../lib/format";

interface ToolEvidenceRecord {
  evidence_id: string;
  evidence_type?: string | null;
  storage_ref?: string | null;
  content_hash?: string | null;
  captured_at?: string | null;
  captured_by?: string | null;
  task_ref?: string | null;
  permission_level?: string | null;
  sensitivity?: string | null;
  lifecycle?: string | null;
  governance?: string | null;
  source_system?: string | null;
  source_pk?: string | null;
  created_at?: string | null;
  updated_at?: string | null;
  trace_id?: string | null;
}

interface ToolEvidenceDetail {
  available: boolean;
  source: string;
  evidence: ToolEvidenceRecord;
  payload?: unknown;
  payload_available: boolean;
  run_id?: string | null;
}

function Value({ value }: { value: string | null | undefined }) {
  return value ? (
    <span className="break-all font-mono text-xs">{value}</span>
  ) : (
    <span className="text-muted">—</span>
  );
}

export function ResearchEvidenceDetailPage() {
  const { evidenceId } = useParams<{ evidenceId: string }>();
  const detail = useApi<ToolEvidenceDetail>(
    evidenceId ? `/api/research/evidence/${encodeURIComponent(evidenceId)}` : null,
  );

  if (detail.loading) {
    return (
      <div>
        <PageHeader title="Evidence 详情" />
        <SkeletonPanel lines={7} />
      </div>
    );
  }
  if (detail.error !== null) {
    return (
      <div>
        <PageHeader title="Evidence 详情" />
        <ErrorPanel error={detail.error} onRetry={detail.retry} />
      </div>
    );
  }

  const evidence = detail.data?.evidence;
  if (!evidence) {
    return (
      <div>
        <PageHeader title="Evidence 详情" />
        <p className="text-sm text-muted">未返回 Evidence 记录。</p>
      </div>
    );
  }

  return (
    <div className="space-y-4" data-testid="tool-evidence-detail">
      <PageHeader
        title="Evidence 详情"
        actions={
          <Link className="btn btn-sm btn-outline" to="/research/evidence">
            返回证据档
          </Link>
        }
      />
      <p className="font-mono text-xs text-muted">{evidence.evidence_id}</p>
      <section className="rounded-surface border border-edge bg-base-100 p-4">
        <div className="flex flex-wrap items-center gap-2">
          <span className="badge badge-sm badge-info">{evidence.evidence_type ?? "unknown"}</span>
          <span className="badge badge-sm badge-outline">source: {detail.data?.source}</span>
          {evidence.lifecycle ? (
            <span className="badge badge-sm badge-outline">{evidence.lifecycle}</span>
          ) : null}
          {evidence.governance ? (
            <span className="badge badge-sm badge-outline">{evidence.governance}</span>
          ) : null}
        </div>
        <h2 className="mt-3 text-sm font-semibold">完整性与来源</h2>
        <dl className="mt-2 grid grid-cols-1 gap-x-4 gap-y-2 sm:grid-cols-[150px_1fr]">
          <dt className="text-xs text-muted">Evidence ID</dt>
          <dd>
            <Value value={evidence.evidence_id} />
          </dd>
          <dt className="text-xs text-muted">SHA-256</dt>
          <dd data-testid="evidence-content-hash">
            <Value value={evidence.content_hash} />
          </dd>
          <dt className="text-xs text-muted">Storage Ref</dt>
          <dd>
            <Value value={evidence.storage_ref} />
          </dd>
          <dt className="text-xs text-muted">Source System</dt>
          <dd>
            <Value value={evidence.source_system} />
          </dd>
          <dt className="text-xs text-muted">Source PK</dt>
          <dd>
            <Value value={evidence.source_pk} />
          </dd>
          <dt className="text-xs text-muted">Captured By</dt>
          <dd>
            <Value value={evidence.captured_by} />
          </dd>
          <dt className="text-xs text-muted">Captured At</dt>
          <dd className="text-xs">{formatDateTime(evidence.captured_at ?? evidence.created_at)}</dd>
          <dt className="text-xs text-muted">Task Ref</dt>
          <dd>
            <Value value={evidence.task_ref} />
          </dd>
          <dt className="text-xs text-muted">Permission</dt>
          <dd>
            <Value value={evidence.permission_level} />
          </dd>
          <dt className="text-xs text-muted">Sensitivity</dt>
          <dd>
            <Value value={evidence.sensitivity} />
          </dd>
          <dt className="text-xs text-muted">Trace ID</dt>
          <dd>
            {evidence.trace_id ? (
              <Link className="link link-primary font-mono text-xs" to="/traces">
                {evidence.trace_id}
              </Link>
            ) : (
              <Value value={evidence.trace_id} />
            )}
          </dd>
          <dt className="text-xs text-muted">Run</dt>
          <dd>
            {detail.data?.run_id ? (
              <Link
                className="link link-primary font-mono text-xs"
                to={`/runs/${encodeURIComponent(detail.data.run_id)}`}
              >
                {detail.data.run_id}
              </Link>
            ) : (
              <Value value={evidence.source_pk?.startsWith("rn-") ? evidence.source_pk : null} />
            )}
          </dd>
        </dl>
      </section>
      <section className="rounded-surface border border-edge bg-base-100 p-4">
        <h2 className="text-sm font-semibold">Payload</h2>
        {detail.data?.payload_available ? (
          <pre className="mt-2 max-h-96 overflow-auto rounded-control bg-base-200 p-3 text-xs">
            {JSON.stringify(detail.data.payload, null, 2)}
          </pre>
        ) : (
          <p className="mt-2 text-xs text-muted">
            当前 Evidence schema 未在数据库行内保存 payload_json；完整内容由 Storage Ref
            指向的受控存储承载。 本页展示内容哈希、采集身份和来源关联，不伪造原始 payload。
          </p>
        )}
      </section>
    </div>
  );
}
