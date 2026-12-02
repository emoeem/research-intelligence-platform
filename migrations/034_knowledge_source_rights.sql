-- Source-level data-rights decisions are separate from content review.
BEGIN IMMEDIATE;

CREATE TABLE IF NOT EXISTS knowledge_source_rights (
  plugin_id                 TEXT NOT NULL,
  plugin_version            TEXT NOT NULL,
  source_url                TEXT NOT NULL,
  source_commit             TEXT NOT NULL DEFAULT '',
  rights_status             TEXT NOT NULL
                              CHECK (rights_status IN ('APPROVED','REJECTED','REVOKED')),
  license_identifier        TEXT NOT NULL,
  license_evidence_url      TEXT NOT NULL
                              CHECK (license_evidence_url LIKE 'https://%' OR license_evidence_url LIKE 'http://%'),
  license_evidence_sha256   TEXT NOT NULL
                              CHECK (length(license_evidence_sha256) = 64
                                     AND license_evidence_sha256 NOT GLOB '*[^0-9a-f]*'),
  storage_scope             TEXT NOT NULL
                              CHECK (storage_scope IN ('none','metadata_only','full_text')),
  attribution_required      INTEGER NOT NULL DEFAULT 0
                              CHECK (attribution_required IN (0,1)),
  attribution_text          TEXT,
  reviewer                  TEXT NOT NULL CHECK (length(trim(reviewer)) > 0),
  reason                    TEXT NOT NULL CHECK (length(trim(reason)) > 0),
  reviewed_at               TEXT NOT NULL,
  PRIMARY KEY (plugin_id, plugin_version, source_url, source_commit),
  CHECK ((rights_status = 'APPROVED' AND storage_scope != 'none')
      OR (rights_status != 'APPROVED' AND storage_scope = 'none')),
  CHECK (attribution_required = 0 OR length(trim(COALESCE(attribution_text,''))) > 0)
);

CREATE TABLE IF NOT EXISTS knowledge_source_rights_review_log (
  review_id                 INTEGER PRIMARY KEY AUTOINCREMENT,
  plugin_id                 TEXT NOT NULL,
  plugin_version            TEXT NOT NULL,
  from_status               TEXT NOT NULL
                              CHECK (from_status IN ('UNREVIEWED','APPROVED','REJECTED','REVOKED')),
  to_status                 TEXT NOT NULL
                              CHECK (to_status IN ('APPROVED','REJECTED','REVOKED')),
  source_url                TEXT NOT NULL,
  source_commit             TEXT NOT NULL DEFAULT '',
  license_identifier        TEXT NOT NULL,
  license_evidence_url      TEXT NOT NULL,
  license_evidence_sha256   TEXT NOT NULL,
  storage_scope             TEXT NOT NULL
                              CHECK (storage_scope IN ('none','metadata_only','full_text')),
  attribution_required      INTEGER NOT NULL CHECK (attribution_required IN (0,1)),
  attribution_text          TEXT,
  reviewer                  TEXT NOT NULL CHECK (length(trim(reviewer)) > 0),
  reason                    TEXT NOT NULL CHECK (length(trim(reason)) > 0),
  created_at                TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS ix_ksr_review_log_source
  ON knowledge_source_rights_review_log(plugin_id, plugin_version, created_at, review_id);

CREATE TRIGGER IF NOT EXISTS knowledge_source_rights_review_log_no_update
BEFORE UPDATE ON knowledge_source_rights_review_log
BEGIN
  SELECT RAISE(ABORT, 'knowledge source rights history is append-only');
END;

CREATE TRIGGER IF NOT EXISTS knowledge_source_rights_review_log_no_delete
BEFORE DELETE ON knowledge_source_rights_review_log
BEGIN
  SELECT RAISE(ABORT, 'knowledge source rights history is append-only');
END;

INSERT OR IGNORE INTO schema_version (version, name, description, applied_at, applied_by)
VALUES (
  34,
  'V1 source-level knowledge data-rights review',
  'Adds source/version-scoped rights decisions with explicit evidence, storage scope, attribution, reviewer rationale, and append-only history. No existing source is implicitly approved.',
  strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
  '034_knowledge_source_rights.sql'
);

PRAGMA user_version = 34;
COMMIT;
