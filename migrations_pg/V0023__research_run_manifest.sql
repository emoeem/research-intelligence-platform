-- Durable storage for sealed research-run manifests and their reproducibility
-- assessments.
--
-- P5 blocker addressed: the Evaluator could assess a manifest that a caller
-- pasted in, but nothing captured or persisted one, so "reproducibility" was a
-- claim about a document that existed only in the request body.
--
-- Design constraints:
--   * The manifest body is stored verbatim as JSONB. It is the sealed artifact,
--     not a set of derived columns: a later schema revision must be able to read
--     an old manifest exactly as it was sealed.
--   * The canonical manifest SHA-256 is the primary key. Re-sealing identical
--     content is idempotent; a changed body yields a different digest and a new
--     row, so a manifest is never silently overwritten.
--   * Assessment columns are a projection of the assessment at seal time. They
--     are derived convenience, not authority: the JSONB body plus the digest is
--     the record of truth.
--   * Nothing here approves anything. A manifest records what happened.

CREATE TABLE IF NOT EXISTS research_run_manifests (
    manifest_sha256 TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    schema_version TEXT NOT NULL,
    captured_at TEXT NOT NULL,
    execution_mode TEXT NOT NULL,
    manifest_body JSONB NOT NULL,
    audit_reconstruction TEXT NOT NULL,
    execution_replay TEXT NOT NULL,
    result_comparison TEXT NOT NULL,
    missing_fields JSONB NOT NULL,
    contains_nondeterminism BOOLEAN NOT NULL,
    replay_note TEXT NOT NULL,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT research_run_manifests_sha_check
        CHECK (manifest_sha256 ~ '^[0-9a-f]{64}$'),
    CONSTRAINT research_run_manifests_schema_check CHECK (btrim(schema_version) <> ''),
    CONSTRAINT research_run_manifests_run_check CHECK (btrim(run_id) <> ''),
    CONSTRAINT research_run_manifests_captured_check CHECK (btrim(captured_at) <> ''),
    CONSTRAINT research_run_manifests_mode_check
        CHECK (execution_mode IN ('host', 'container', 'mixed')),
    CONSTRAINT research_run_manifests_state_check CHECK (
        audit_reconstruction IN ('COMPLETE', 'INCOMPLETE', 'BLOCKED')
        AND execution_replay IN ('COMPLETE', 'INCOMPLETE', 'BLOCKED')
        AND result_comparison IN ('COMPLETE', 'INCOMPLETE', 'BLOCKED')
    ),
    CONSTRAINT research_run_manifests_missing_check
        CHECK (jsonb_typeof(missing_fields) = 'array'),
    CONSTRAINT research_run_manifests_body_check
        CHECK (jsonb_typeof(manifest_body) = 'object')
);

CREATE INDEX IF NOT EXISTS idx_research_run_manifests_run
    ON research_run_manifests(run_id, recorded_at DESC);

-- A replay attempt is an event, not an update to the manifest: the manifest is
-- immutable, so a second attempt appends a new row. This keeps the honest
-- distinction between "we recorded replay inputs" and "we actually re-ran it".
CREATE TABLE IF NOT EXISTS research_run_replays (
    replay_id TEXT PRIMARY KEY,
    manifest_sha256 TEXT NOT NULL REFERENCES research_run_manifests(manifest_sha256)
        ON DELETE RESTRICT,
    attempted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    replayed_by TEXT NOT NULL,
    replay_mode TEXT NOT NULL,
    outcome TEXT NOT NULL,
    output_sha256 TEXT,
    output_diff JSONB,
    note TEXT NOT NULL,
    CONSTRAINT research_run_replays_mode_check
        CHECK (replay_mode IN ('tool-reinvocation', 'recorded-only')),
    CONSTRAINT research_run_replays_outcome_check
        CHECK (outcome IN ('IDENTICAL', 'DIFFERENT', 'NOT_REPLAYABLE', 'FAILED')),
    CONSTRAINT research_run_replays_by_check CHECK (btrim(replayed_by) <> ''),
    CONSTRAINT research_run_replays_note_check CHECK (btrim(note) <> ''),
    CONSTRAINT research_run_replays_output_check CHECK (
        output_sha256 IS NULL OR output_sha256 ~ '^[0-9a-f]{64}$'
    )
);

CREATE INDEX IF NOT EXISTS idx_research_run_replays_manifest
    ON research_run_replays(manifest_sha256, attempted_at DESC);
