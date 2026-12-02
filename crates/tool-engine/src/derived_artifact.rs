//! Materialize immutable JSON derived from a successful ToolRun.

use database::Pool;
use database::rusqlite::OptionalExtension;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A registered artifact reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DerivedArtifact {
    /// Stable artifact ID.
    pub artifact_id: String,
    /// ToolRun that produced the source evidence.
    pub run_id: String,
    /// Trace associated with the source run.
    pub trace_id: String,
    /// Canonical artifact URI.
    pub uri: String,
    /// Lowercase SHA-256 of the exact materialized bytes.
    pub sha256: String,
    /// Number of materialized bytes.
    pub size_bytes: u64,
}

/// Materialize and register an immutable JSON artifact derived from a ToolRun.
///
/// The payload hash must match the source Evidence hash. The source ToolRun must
/// be terminal and have the same Trace ID. Registration is idempotent for the
/// same run/evidence/body, and rejects a conflicting row or file.
pub fn register_evidence_snapshot(
    pool: &Pool,
    artifacts_root: &Path,
    run_id: &str,
    expected_trace_id: &str,
    evidence_id: &str,
    payload: &[u8],
    expected_sha256: &str,
) -> Result<DerivedArtifact, String> {
    if !safe_uri_component(run_id) || !safe_uri_component(expected_trace_id) {
        return Err("run_id and trace_id must be non-empty URI-safe identifiers".to_owned());
    }
    if evidence_id.is_empty() || !is_lower_sha256(expected_sha256) {
        return Err("evidence_id and lowercase SHA-256 are required".to_owned());
    }
    let actual_sha256 = format!("{:x}", Sha256::digest(payload));
    if actual_sha256 != expected_sha256 {
        return Err(format!(
            "evidence payload hash mismatch: expected {expected_sha256}, got {actual_sha256}"
        ));
    }

    let identity = format!("report-evidence\0{run_id}\0{evidence_id}\0{actual_sha256}");
    let identity_hash = format!("{:x}", Sha256::digest(identity.as_bytes()));
    let artifact_id = format!("art-{}", &identity_hash[..32]);
    let uri = format!("ripartifact://{run_id}/{artifact_id}");
    let size_bytes = payload.len() as u64;
    let path = artifact_path(artifacts_root, &artifact_id);

    let result = pool.with_tx(|tx| {
        let run: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT status, trace_id FROM tool_run WHERE run_id = ?1",
                [run_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((status, trace_id)) = run else {
            return Err(database::DbError::Validation(format!(
                "source ToolRun {run_id} does not exist"
            )));
        };
        if !matches!(
            status.as_str(),
            "SUCCEEDED" | "FAILED" | "TIMED_OUT" | "CANCELLED"
        ) {
            return Err(database::DbError::Validation(format!(
                "source ToolRun {run_id} is not terminal (status: {status})"
            )));
        }
        if trace_id.as_deref() != Some(expected_trace_id) {
            return Err(database::DbError::Validation(format!(
                "source ToolRun {run_id} trace_id does not match the Evidence trace"
            )));
        }

        let existing: Option<(String, String, i64, Option<String>)> = tx
            .query_row(
                "SELECT uri, sha256, size_bytes, trace_id FROM artifact WHERE artifact_id = ?1",
                [&artifact_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        if let Some((stored_uri, stored_sha, stored_size, stored_trace)) = existing {
            if stored_uri != uri
                || stored_sha != actual_sha256
                || stored_size != size_bytes as i64
                || stored_trace.as_deref() != Some(expected_trace_id)
            {
                return Err(database::DbError::Validation(format!(
                    "artifact ID collision for {artifact_id}"
                )));
            }
            verify_file(&path, payload).map_err(database::DbError::Io)?;
            return Ok(());
        }

        write_file(&path, payload).map_err(database::DbError::Io)?;
        tx.execute(
            "INSERT INTO artifact (artifact_id, run_id, role, uri, sha256, size_bytes,
             mime_type, provenance, trace_id, created_at, schema_version)
             VALUES (?1, ?2, 'attachment', ?3, ?4, ?5, 'application/json',
                     'P5 research evidence snapshot', ?6, ?7, 1)",
            database::rusqlite::params![
                artifact_id,
                run_id,
                uri,
                actual_sha256,
                size_bytes as i64,
                expected_trace_id,
                domain::time::now_iso(),
            ],
        )?;
        Ok(())
    });
    result
        .map_err(|error| format!("cannot register evidence artifact for {evidence_id}: {error}"))?;

    Ok(DerivedArtifact {
        artifact_id,
        run_id: run_id.to_owned(),
        trace_id: expected_trace_id.to_owned(),
        uri,
        sha256: actual_sha256,
        size_bytes,
    })
}

fn artifact_path(root: &Path, artifact_id: &str) -> PathBuf {
    root.join("derived").join(format!("{artifact_id}.json"))
}

fn write_file(path: &Path, payload: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("artifact path has no parent"))?;
    fs::create_dir_all(parent)?;
    if fs::symlink_metadata(parent)?.file_type().is_symlink() {
        return Err(std::io::Error::other(
            "artifact directory must not be a symlink",
        ));
    }
    if path.exists() {
        return verify_file(path, payload);
    }

    let temp_path = path.with_extension(format!("json.tmp-{}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)?;
    file.write_all(payload)?;
    file.sync_all()?;
    match fs::rename(&temp_path, path) {
        Ok(()) => Ok(()),
        Err(error) if path.exists() => {
            let _ = fs::remove_file(&temp_path);
            verify_file(path, payload).map_err(|_| error)
        }
        Err(error) => {
            let _ = fs::remove_file(&temp_path);
            Err(error)
        }
    }
}

fn verify_file(path: &Path, payload: &[u8]) -> std::io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(std::io::Error::other(
            "artifact path must be a regular file",
        ));
    }
    if fs::read(path)? != payload {
        return Err(std::io::Error::other(
            "existing artifact bytes differ from evidence payload",
        ));
    }
    Ok(())
}

fn safe_uri_component(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
}

fn is_lower_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;
    use database::{DbPath, PoolConfig};
    use sha2::{Digest, Sha256};
    use std::time::Duration;

    fn test_pool() -> Pool {
        let pool = Pool::open(PoolConfig {
            path: DbPath::Memory,
            readonly: false,
            max_connections: 1,
            busy_timeout: Duration::from_secs(2),
        })
        .unwrap();
        let migrations = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
        database::migrate(&pool, &migrations).unwrap();
        pool.with_conn(|conn| {
            conn.execute(
                "INSERT INTO tool (tool_id, name, created_at, updated_at) VALUES ('tool:test', 'test', 'now', 'now')",
                [],
            )?;
            conn.execute(
                "INSERT INTO tool_run (run_id, tool_id, workspace_id, status, trace_id, created_at, updated_at)
                 VALUES ('run-test', 'tool:test', 'default', 'SUCCEEDED', 'trace-test', 'now', 'now')",
                [],
            )?;
            Ok::<_, database::rusqlite::Error>(())
        })
        .unwrap();
        pool
    }

    fn test_root() -> PathBuf {
        std::env::temp_dir().join(format!(
            "rip-derived-artifact-test-{}-{}",
            std::process::id(),
            domain::time::now_compact_micros()
        ))
    }

    #[test]
    fn registration_materializes_exact_bytes_and_is_idempotent() {
        let pool = test_pool();
        let root = test_root();
        let payload = br#"{"evidence":"snapshot"}"#;
        let sha = format!("{:x}", Sha256::digest(payload));
        let first = register_evidence_snapshot(
            &pool,
            &root,
            "run-test",
            "trace-test",
            "re-test",
            payload,
            &sha,
        )
        .unwrap();
        let second = register_evidence_snapshot(
            &pool,
            &root,
            "run-test",
            "trace-test",
            "re-test",
            payload,
            &sha,
        )
        .unwrap();

        assert_eq!(first, second);
        assert_eq!(
            fs::read(artifact_path(&root, &first.artifact_id)).unwrap(),
            payload
        );
        let count = pool
            .with_conn(|conn| {
                conn.query_row(
                    "SELECT COUNT(*) FROM artifact WHERE artifact_id = ?1",
                    [&first.artifact_id],
                    |row| row.get::<_, i64>(0),
                )
            })
            .unwrap();
        assert_eq!(count, 1);

        fs::remove_file(artifact_path(&root, &first.artifact_id)).unwrap();
        fs::remove_dir(root.join("derived")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn registration_rejects_hash_or_trace_mismatch_before_writing() {
        let pool = test_pool();
        let root = test_root();
        let payload = br#"{"evidence":"snapshot"}"#;
        let sha = format!("{:x}", Sha256::digest(payload));

        let hash_error = register_evidence_snapshot(
            &pool,
            &root,
            "run-test",
            "trace-test",
            "re-test",
            payload,
            &"0".repeat(64),
        )
        .unwrap_err();
        assert!(hash_error.contains("payload hash mismatch"));

        let trace_error = register_evidence_snapshot(
            &pool,
            &root,
            "run-test",
            "trace-other",
            "re-test",
            payload,
            &sha,
        )
        .unwrap_err();
        assert!(trace_error.contains("trace_id does not match"));
        assert!(!root.exists());
    }
}
