//! Source-level rights decisions. These are independent from per-entry content
//! review and are required before extended knowledge sources can be ingested.

use database::rusqlite::OptionalExtension;
use database::Pool;
use domain::time::now_iso;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::RuntimeError;

/// A reviewer decision about one plugin source snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightsStatus {
    /// Rights evidence permits the declared storage scope.
    Approved,
    /// Rights evidence does not permit ingestion.
    Rejected,
    /// Previously approved rights have been withdrawn or expired.
    Revoked,
}

impl RightsStatus {
    /// Stored status spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "APPROVED",
            Self::Rejected => "REJECTED",
            Self::Revoked => "REVOKED",
        }
    }

    /// Parse a status from the CLI/API spelling.
    pub fn parse(value: &str) -> Result<Self, RuntimeError> {
        match value {
            "APPROVED" => Ok(Self::Approved),
            "REJECTED" => Ok(Self::Rejected),
            "REVOKED" => Ok(Self::Revoked),
            _ => Err(RuntimeError::new(
                "rights_status_invalid",
                "rights status must be APPROVED, REJECTED, or REVOKED",
            )),
        }
    }
}

/// Maximum content persistence allowed by an approved source rights decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageScope {
    /// No source-derived entry content may be stored or served.
    None,
    /// Metadata may be stored and served; source body is excluded.
    MetadataOnly,
    /// Full text may be stored and served when the per-kind policy permits it.
    FullText,
}

impl StorageScope {
    /// Stored scope spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::MetadataOnly => "metadata_only",
            Self::FullText => "full_text",
        }
    }

    /// Parse a scope from the CLI/API spelling.
    pub fn parse(value: &str) -> Result<Self, RuntimeError> {
        match value {
            "none" => Ok(Self::None),
            "metadata_only" => Ok(Self::MetadataOnly),
            "full_text" => Ok(Self::FullText),
            _ => Err(RuntimeError::new(
                "rights_storage_scope_invalid",
                "storage scope must be none, metadata_only, or full_text",
            )),
        }
    }
}

/// Rights review input. A complete evidence record is required for every
/// decision, including rejection and revocation, so the history is self-contained.
#[derive(Debug, Clone)]
pub struct RightsDecision {
    /// Selected rights state.
    pub status: RightsStatus,
    /// SPDX identifier or an explicit source-specific rights label.
    pub license_identifier: String,
    /// Official evidence URL supporting the decision.
    pub evidence_url: String,
    /// SHA-256 of the reviewed evidence bytes.
    pub evidence_sha256: String,
    /// Maximum permitted persistence scope.
    pub storage_scope: StorageScope,
    /// Whether downstream use must preserve attribution.
    pub attribution_required: bool,
    /// Required attribution text, when applicable.
    pub attribution_text: Option<String>,
    /// Human reviewer identity.
    pub reviewer: String,
    /// Human rationale for the decision.
    pub reason: String,
}

/// Persisted source rights state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRightsRecord {
    /// Source URL recorded from the plugin manifest.
    pub source_url: String,
    /// Pinned source commit, when the manifest declares one.
    pub source_commit: Option<String>,
    /// Current rights status.
    pub rights_status: String,
    /// Maximum permitted persistence scope.
    pub storage_scope: String,
    /// Declared license or rights label.
    pub license_identifier: String,
    /// Whether downstream use must preserve attribution.
    pub attribution_required: bool,
    /// Required attribution text.
    pub attribution_text: Option<String>,
    /// Reviewer identity.
    pub reviewer: String,
    /// Rationale recorded for the current decision.
    pub reason: String,
    /// Decision timestamp.
    pub reviewed_at: String,
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn valid_http_url(value: &str) -> bool {
    value.starts_with("https://") || value.starts_with("http://")
}

/// Record a source-level rights decision and append its audit history atomically.
pub fn set_source_rights(
    pool: &Pool,
    audit: &audit_engine::AuditEngine,
    plugin_id: &str,
    plugin_version: &str,
    source_url: &str,
    source_commit: Option<&str>,
    decision: &RightsDecision,
) -> Result<SourceRightsRecord, RuntimeError> {
    let attribution_text = decision
        .attribution_text
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if plugin_id.trim().is_empty()
        || plugin_version.trim().is_empty()
        || source_url.trim().is_empty()
        || decision.reviewer.trim().is_empty()
        || decision.reason.trim().is_empty()
        || decision.license_identifier.trim().is_empty()
        || !valid_http_url(&decision.evidence_url)
        || !is_sha256(&decision.evidence_sha256)
        || (decision.attribution_required && attribution_text.is_none())
        || (decision.status == RightsStatus::Approved
            && decision.storage_scope == StorageScope::None)
        || (decision.status != RightsStatus::Approved
            && decision.storage_scope != StorageScope::None)
    {
        return Err(RuntimeError::new(
            "rights_evidence_invalid",
            "rights review requires source identity, reviewer, reason, HTTP(S) evidence URL, lowercase SHA-256, attribution text when required, and a status-compatible storage scope",
        ));
    }

    let reviewed_at = now_iso();
    let (from_status, record) = pool
        .with_tx(|connection| {
            let existing: Option<String> = connection
                .query_row(
                    "SELECT rights_status FROM knowledge_source_rights
                     WHERE plugin_id = ?1 AND plugin_version = ?2
                       AND source_url = ?3 AND source_commit = ?4",
                    database::rusqlite::params![
                        plugin_id,
                        plugin_version,
                        source_url,
                        source_commit.unwrap_or_default()
                    ],
                    |row| row.get(0),
                )
                .optional()?;
            let from_status = existing.unwrap_or_else(|| "UNREVIEWED".to_string());
            connection.execute(
                "INSERT INTO knowledge_source_rights (
                    plugin_id, plugin_version, source_url, source_commit, rights_status,
                    license_identifier, license_evidence_url, license_evidence_sha256,
                    storage_scope, attribution_required, attribution_text, reviewer,
                    reason, reviewed_at
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
                 ON CONFLICT(plugin_id, plugin_version, source_url, source_commit) DO UPDATE SET
                    source_url=excluded.source_url,
                    source_commit=excluded.source_commit,
                    rights_status=excluded.rights_status,
                    license_identifier=excluded.license_identifier,
                    license_evidence_url=excluded.license_evidence_url,
                    license_evidence_sha256=excluded.license_evidence_sha256,
                    storage_scope=excluded.storage_scope,
                    attribution_required=excluded.attribution_required,
                    attribution_text=excluded.attribution_text,
                    reviewer=excluded.reviewer,
                    reason=excluded.reason,
                    reviewed_at=excluded.reviewed_at",
                database::rusqlite::params![
                    plugin_id,
                    plugin_version,
                    source_url,
                    source_commit.unwrap_or_default(),
                    decision.status.as_str(),
                    decision.license_identifier.trim(),
                    decision.evidence_url.trim(),
                    decision.evidence_sha256,
                    decision.storage_scope.as_str(),
                    decision.attribution_required as i64,
                    attribution_text,
                    decision.reviewer.trim(),
                    decision.reason.trim(),
                    reviewed_at,
                ],
            )?;
            connection.execute(
                "INSERT INTO knowledge_source_rights_review_log (
                    plugin_id, plugin_version, from_status, to_status, source_url,
                    source_commit, license_identifier, license_evidence_url,
                    license_evidence_sha256, storage_scope, attribution_required,
                    attribution_text, reviewer, reason, created_at
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
                database::rusqlite::params![
                    plugin_id,
                    plugin_version,
                    from_status,
                    decision.status.as_str(),
                    source_url,
                    source_commit.unwrap_or_default(),
                    decision.license_identifier.trim(),
                    decision.evidence_url.trim(),
                    decision.evidence_sha256,
                    decision.storage_scope.as_str(),
                    decision.attribution_required as i64,
                    attribution_text,
                    decision.reviewer.trim(),
                    decision.reason.trim(),
                    reviewed_at,
                ],
            )?;
            Ok::<_, database::rusqlite::Error>((
                from_status,
                SourceRightsRecord {
                    source_url: source_url.to_string(),
                    source_commit: source_commit.map(str::to_string),
                    rights_status: decision.status.as_str().to_string(),
                    storage_scope: decision.storage_scope.as_str().to_string(),
                    license_identifier: decision.license_identifier.trim().to_string(),
                    attribution_required: decision.attribution_required,
                    attribution_text: attribution_text.map(str::to_string),
                    reviewer: decision.reviewer.trim().to_string(),
                    reason: decision.reason.trim().to_string(),
                    reviewed_at: reviewed_at.clone(),
                },
            ))
        })
        .map_err(|error: database::DbError| RuntimeError::new("db", error.to_string()))?;

    audit.emit_best_effort(
        domain::audit::AuditEvent::new(
            decision.reviewer.trim(),
            audit_engine::plugin_actions::KNOWLEDGE_RIGHTS_REVIEW,
        )
        .with_entity("plugin", plugin_id)
        .with_detail(
            json!({
                "plugin_version": plugin_version,
                "from": from_status,
                "to": record.rights_status,
                "storage_scope": record.storage_scope,
                "license_identifier": record.license_identifier,
                "evidence_url": decision.evidence_url,
                "evidence_sha256": decision.evidence_sha256,
                "reviewer": record.reviewer,
                "reason": record.reason,
            })
            .to_string(),
        ),
    );
    Ok(record)
}

/// Read the source-level rights record; absent rows are deliberately not approved.
pub fn source_rights(
    pool: &Pool,
    plugin_id: &str,
    plugin_version: &str,
    source_url: &str,
    source_commit: Option<&str>,
) -> Result<Option<SourceRightsRecord>, RuntimeError> {
    pool.with_conn(|connection| {
        connection
            .query_row(
                "SELECT source_url, source_commit, rights_status, storage_scope,
                        license_identifier, attribution_required, attribution_text,
                        reviewer, reason, reviewed_at
                 FROM knowledge_source_rights
                 WHERE plugin_id = ?1 AND plugin_version = ?2
                   AND source_url = ?3 AND source_commit = ?4",
                database::rusqlite::params![
                    plugin_id,
                    plugin_version,
                    source_url,
                    source_commit.unwrap_or_default()
                ],
                |row| {
                    let source_commit: String = row.get(1)?;
                    Ok(SourceRightsRecord {
                        source_url: row.get(0)?,
                        source_commit: (!source_commit.is_empty()).then_some(source_commit),
                        rights_status: row.get(2)?,
                        storage_scope: row.get(3)?,
                        license_identifier: row.get(4)?,
                        attribution_required: row.get::<_, i64>(5)? != 0,
                        attribution_text: row.get(6)?,
                        reviewer: row.get(7)?,
                        reason: row.get(8)?,
                        reviewed_at: row.get(9)?,
                    })
                },
            )
            .optional()
    })
    .map_err(|error: database::DbError| RuntimeError::new("db", error.to_string()))
}

/// Manifest 是否声明了 `attack_stix_json` 目录解析器（来源权利闸的适用范围）。
fn declares_attack_stix_parser(manifest: &serde_json::Value) -> bool {
    manifest
        .get("capabilities")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|capabilities| {
            capabilities.iter().any(|capability| {
                capability.get("type").and_then(serde_json::Value::as_str)
                    == Some("knowledge_source")
                    && capability
                        .pointer("/provides/kinds/catalog_entry/parser")
                        .and_then(serde_json::Value::as_str)
                        == Some("attack_stix_json")
            })
        })
}

/// ATT&CK STIX 来源的权利前置闸。
///
/// 声明 `attack_stix_json` 解析器的来源必须已有 **APPROVED** 且
/// `storage_scope` 非 `none` 的来源级权利记录，许可标识与 Manifest 完全一致，
/// 且 reviewer / reviewed_at / 必要 attribution 齐备；否则一律拒绝摄取与投影
/// （fail-closed：权利缺失不等于默许）。
pub fn validate_stix_source_rights(
    pool: &Pool,
    plugin_manifest: &serde_json::Value,
) -> Result<(), RuntimeError> {
    if !declares_attack_stix_parser(plugin_manifest) {
        return Ok(());
    }
    let plugin_id = plugin_manifest
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| RuntimeError::new("manifest_invalid", "plugin manifest has no `id`"))?;
    let plugin_version = plugin_manifest
        .get("version")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| RuntimeError::new("manifest_invalid", "plugin manifest has no `version`"))?;
    let source_url = plugin_manifest
        .pointer("/source/path")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            RuntimeError::new("manifest_invalid", "plugin manifest has no `source.path`")
        })?;
    let source_commit = plugin_manifest
        .pointer("/capabilities/0/provides/kinds/catalog_entry/source_commit")
        .and_then(serde_json::Value::as_str);
    let license_identifier = plugin_manifest
        .get("license")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| RuntimeError::new("manifest_invalid", "plugin manifest has no `license`"))?;

    let record = source_rights(pool, plugin_id, plugin_version, source_url, source_commit)?
        .ok_or_else(|| {
            RuntimeError::new(
                "source_rights_unreviewed",
                "source rights review is required before ingesting the pinned ATT&CK bundle",
            )
        })?;
    let attribution_ok = !record.attribution_required
        || record
            .attribution_text
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty());
    if record.rights_status != RightsStatus::Approved.as_str()
        || record.storage_scope == StorageScope::None.as_str()
        || record.license_identifier != license_identifier
        || record.reviewer.trim().is_empty()
        || record.reviewed_at.trim().is_empty()
        || !attribution_ok
    {
        return Err(RuntimeError::new(
            "source_rights_scope_invalid",
            "the pinned ATT&CK bundle requires an APPROVED rights record with a non-none storage scope, the declared license, a named reviewer and complete attribution",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> Pool {
        let pool = Pool::open(database::PoolConfig {
            path: database::DbPath::Memory,
            readonly: false,
            max_connections: 1,
            busy_timeout: std::time::Duration::from_secs(2),
        })
        .unwrap();
        database::migrate(
            &pool,
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations"),
        )
        .unwrap();
        pool
    }

    fn decision(status: RightsStatus, scope: StorageScope) -> RightsDecision {
        RightsDecision {
            status,
            license_identifier: "CC-BY-4.0".to_string(),
            evidence_url: "https://example.test/license".to_string(),
            evidence_sha256: "a".repeat(64),
            storage_scope: scope,
            attribution_required: true,
            attribution_text: Some("Example author".to_string()),
            reviewer: "reviewer:test".to_string(),
            reason: "Recorded against official license evidence".to_string(),
        }
    }

    #[test]
    fn rights_decisions_are_snapshot_scoped_and_append_only() {
        let pool = pool();
        let audit = audit_engine::AuditEngine::new(pool.clone());
        let source_url = "https://example.test/repository";

        let approved = set_source_rights(
            &pool,
            &audit,
            "plugin.example",
            "1.0.0",
            source_url,
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            &decision(RightsStatus::Approved, StorageScope::FullText),
        )
        .unwrap();
        assert_eq!(approved.rights_status, "APPROVED");
        assert_eq!(approved.storage_scope, "full_text");

        let other_snapshot = source_rights(
            &pool,
            "plugin.example",
            "1.0.0",
            source_url,
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
        )
        .unwrap();
        assert!(other_snapshot.is_none());

        set_source_rights(
            &pool,
            &audit,
            "plugin.example",
            "1.0.0",
            source_url,
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            &decision(RightsStatus::Revoked, StorageScope::None),
        )
        .unwrap();
        assert_eq!(
            source_rights(
                &pool,
                "plugin.example",
                "1.0.0",
                source_url,
                Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
            )
            .unwrap()
            .unwrap()
            .rights_status,
            "REVOKED"
        );

        let (history_count, update_rejected): (i64, bool) = pool
            .with_conn(|connection| {
                let count = connection.query_row(
                    "SELECT COUNT(*) FROM knowledge_source_rights_review_log",
                    [],
                    |row| row.get(0),
                )?;
                let update = connection.execute(
                    "UPDATE knowledge_source_rights_review_log SET reason='rewritten'",
                    [],
                );
                Ok::<_, database::rusqlite::Error>((count, update.is_err()))
            })
            .unwrap();
        assert_eq!(history_count, 2);
        assert!(update_rejected, "rights history must be immutable");
    }

    #[test]
    fn full_text_approval_rejects_missing_or_malformed_evidence() {
        let pool = pool();
        let audit = audit_engine::AuditEngine::new(pool.clone());
        let mut invalid = decision(RightsStatus::Approved, StorageScope::FullText);
        invalid.evidence_sha256 = "not-a-hash".to_string();
        let error = set_source_rights(
            &pool,
            &audit,
            "plugin.example",
            "1.0.0",
            "https://example.test/repository",
            None,
            &invalid,
        )
        .unwrap_err();
        assert_eq!(error.code, "rights_evidence_invalid");
    }
}
