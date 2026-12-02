# P5 bounded human qrel review slice

This slice adds an operational UI and API for explicit human retrieval judgments
without changing the historical M4 review batch or its waiver.

Automated evaluation is the normal project workflow and does not require human
reviewer API keys. This page is an optional human-ground-truth review tool only;
AI-produced assessments must remain labeled as AI-assisted and cannot be
reported as human judgments or authoritative ground truth.

Run the existing AI-assisted characterization evaluator directly; it reads the
snapshot and prints metrics without creating a review batch or requiring a
reviewer identity:

```sh
uv run --no-project --python python3 apps/server/rip_retrieval_evaluator.py \
  --labeled docs/knowledge-governance/retrieval-qrel-labeled-v3-2026-11-28.jsonl \
  --label-mode ai-assisted-characterization
```

The current 301-row snapshot produced `mrr=0.9286`, `ndcg@10=0.9287`,
`recall@5=0.8017`, and `recall@10=1.0`. Its result explicitly reports
`human_ground_truth_claim=false`; these are AI-assisted characterization
metrics, not human-ground-truth Accuracy.

The Research QREL page now reads the same report from the authenticated,
read-only `GET /api/retrieval-evaluation` endpoint. The server pins its default
input to the existing v3 snapshot; `RP_QREL_EVAL_FILE` may select another
`retrieval-qrel-labeled*.jsonl` only from `docs/knowledge-governance/`. The
endpoint rejects paths outside that directory, oversized/malformed data, and
labels that cannot be evaluated in the AI-assisted mode. It never writes to the
review sidecar or the production database. The normal server Bearer
authentication still applies, but no reviewer-specific key or allowlist entry
is involved.

## Boundaries

- The M4 Batch 001 waiver remains in force: sampled user acceptance, 0/140
  per-pair human grades, and no numerical relevance metrics. Its batch ID is
  rejected by the new workflow.
- A new `p5-qrel-*` batch can only snapshot an ungraded
  `retrieval-qrel-task*.jsonl` under `docs/knowledge-governance/`.
- The snapshot is SHA-256 pinned. Sources containing any non-null relevance
  value or annotator are rejected; AI-assisted labels cannot be imported.
- At most 50 ranked results may be loaded. Larger task files fail instead of
  being silently truncated; prepare a separately approved smaller sample first.
- Only an explicit integer grade 0, 1, 2, or 3 can be submitted. The audit
  record includes annotator ID, authenticated API caller, UTC timestamp, source
  snapshot hash, rationale, and revision. Corrections append a revision.
- Metrics are absent until every ranked task has a judgment. Rank-0 `NO_RESULT`
  probes are retained as ungraded probes and are not counted as gradeable tasks.
- Persistence is delegated from `rp_server.py` to
  `rip_qrel_review_store.py`, and is hard-limited to
  `apps/server/.qrel-review-dev/review.sqlite3`. No production migration or
  `platform*.db` is used. Writes require Bearer auth; body-supplied caller IDs
  and AI suggestion fields are not accepted. The sidecar directory and SQLite
  file are restricted to owner-only permissions (0700 and 0600).

## Enable a separate development batch

Configure the server with an isolated development store (the default path is
already isolated) and an explicitly prepared, ungraded small task snapshot:

```sh
export RP_QREL_REVIEW_DB="$PWD/apps/server/.qrel-review-dev/review.sqlite3"
export RP_QREL_TASK_FILE="$PWD/docs/knowledge-governance/retrieval-qrel-task-approved-sample.jsonl"
export RP_QREL_HUMAN_CALLERS="reviewer-1,reviewer-2"
```

The configured task file must be a `retrieval-qrel-task*.jsonl`, contain no
grades or annotators, and have no more than 50 ranked results. A full larger
candidate set is refused. The `/research/qrel-review` page creates a new
`p5-qrel-*` batch and collects explicit judgments; it does not populate grades
on creation. Judging requires Bearer authentication with a named caller also
listed in `RP_QREL_HUMAN_CALLERS`. Each value is an existing `caller.caller_id`
from the platform API-key registry, linked to that reviewer's individual active
API key; it is not the API key/token itself. The server derives the caller from
the Bearer key, not from a request field. The shared legacy `default` identity
is always rejected because it cannot identify an individual reviewer.
This optional setup is not needed to run automated evaluation.

The existing `retrieval-qrel-task-2026-11-28.jsonl` contains 301 rows (299
ranked results and two rank-0 probes) and is intentionally not imported because
it exceeds the 50-result cap. Its associated AI-assisted v3 labels remain
untouched. No new sample or grade was generated during implementation.
