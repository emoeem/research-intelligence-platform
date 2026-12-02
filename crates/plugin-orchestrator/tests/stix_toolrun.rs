use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use database::{migrate, DbPath, Pool, PoolConfig};
use plugin_runtime::source_rights::{RightsDecision, RightsStatus, StorageScope};
use serde_json::{json, Value};
use tool_registry::Registry;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "stix-orchestrator-{}-{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn pool() -> Pool {
    let pool = Pool::open(PoolConfig {
        path: DbPath::Memory,
        readonly: false,
        max_connections: 1,
        busy_timeout: Duration::from_secs(5),
    })
    .unwrap();
    migrate(&pool, &repo_root().join("migrations")).unwrap();
    pool
}

fn worker_ready() -> bool {
    let python = repo_root().join("workers/python/.venv/bin/python");
    python.is_file()
        && Command::new(python)
            .args(["-I", "-c", "import stix2"])
            .status()
            .is_ok_and(|status| status.success())
}

fn attack_manifest() -> Value {
    serde_json::from_slice(
        &fs::read(repo_root().join("manifests/plugins/knowledge.attack-stix.json")).unwrap(),
    )
    .unwrap()
}

fn register_tool(pool: &Pool) {
    plugin_orchestrator::register_stix_decoder_tool(pool).unwrap();
    let registry = Registry::open(pool.clone());
    assert_eq!(
        registry
            .query("rip.knowledge.stix.decode")
            .unwrap()
            .current_version,
        Some("0.1.2".to_string())
    );
}

fn approve_rights(pool: &Pool, manifest: &Value) {
    let audit = audit_engine::AuditEngine::new(pool.clone());
    let source_url = manifest["source"]["path"].as_str().unwrap();
    let source_commit = manifest
        .pointer("/capabilities/0/provides/kinds/catalog_entry/source_commit")
        .and_then(Value::as_str)
        .unwrap();
    plugin_runtime::source_rights::set_source_rights(
        pool,
        &audit,
        manifest["id"].as_str().unwrap(),
        manifest["version"].as_str().unwrap(),
        source_url,
        Some(source_commit),
        &RightsDecision {
            status: RightsStatus::Approved,
            license_identifier: manifest["license"].as_str().unwrap().to_string(),
            evidence_url: "https://attack.mitre.org/resources/attack-data-and-tools/".to_string(),
            evidence_sha256: "a".repeat(64),
            storage_scope: StorageScope::MetadataOnly,
            attribution_required: true,
            attribution_text: Some("MITRE ATT&CK".to_string()),
            reviewer: "test-reviewer".to_string(),
            reason: "Test-only pinned snapshot decision".to_string(),
        },
    )
    .unwrap();
}

fn write_attack_bundle(package_dir: &Path) {
    let bundle = json!({
        "type": "bundle",
        "id": "bundle--00000000-0000-4000-8000-000000000001",
        "objects": [{
            "type": "attack-pattern",
            "spec_version": "2.1",
            "id": "attack-pattern--00000000-0000-4000-8000-000000000002",
            "created": "2025-01-01T00:00:00.000Z",
            "modified": "2025-01-01T00:00:00.000Z",
            "name": "Abuse Elevation Control Mechanism",
            "description": "Fixture description",
            "external_references": [{
                "source_name": "mitre-attack",
                "external_id": "T1548.002"
            }],
            "x_mitre_platforms": ["Windows"],
            "x_mitre_domains": ["enterprise-attack"],
            "x_mitre_deprecated": false
        }]
    });
    fs::write(
        package_dir.join("enterprise-attack.json"),
        serde_json::to_vec(&bundle).unwrap(),
    )
    .unwrap();
}

fn toolrun_count(pool: &Pool) -> i64 {
    pool.with_conn(|connection| {
        connection.query_row(
            "SELECT COUNT(*) FROM tool_run WHERE tool_id = 'rip.knowledge.stix.decode'",
            [],
            |row| row.get(0),
        )
    })
    .unwrap()
}

#[test]
fn direct_ingest_and_source_sync_use_the_same_real_toolrun_decoder() {
    if !worker_ready() {
        eprintln!("SKIP: project Python venv does not have the locked stix2 dependency");
        return;
    }

    let pool = pool();
    let manifest = attack_manifest();
    register_tool(&pool);
    approve_rights(&pool, &manifest);
    let package_dir = TempDir::new();
    write_attack_bundle(package_dir.path());

    let ingest_report = plugin_orchestrator::ingest_knowledge_source(
        &pool,
        &manifest,
        package_dir.path(),
        &plugin_runtime::IngestOptions::default(),
    )
    .unwrap();
    assert_eq!(ingest_report.counts["catalog_entry"], 1);
    assert_eq!(toolrun_count(&pool), 1);

    let stored_body: String = pool
        .with_conn(|connection| {
            connection.query_row(
                "SELECT body FROM knowledge_source_entry WHERE plugin_id = ?1 AND item_key = ?2",
                ["knowledge.attack-stix", "T1548.002"],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert!(
        stored_body.is_empty(),
        "metadata-only rights must strip body"
    );

    let sync_report = plugin_orchestrator::sync_knowledge_source(
        &pool,
        &manifest,
        package_dir.path(),
        &plugin_runtime::SyncOptions {
            retries: 0,
            ..plugin_runtime::SyncOptions::default()
        },
    )
    .unwrap();
    assert!(sync_report.ok, "{sync_report:?}");
    assert_eq!(sync_report.attempts.len(), 1);
    assert_eq!(toolrun_count(&pool), 2);
}

#[test]
fn generic_stix_interop_import_export_uses_real_toolruns() {
    if !worker_ready() {
        eprintln!("SKIP: project Python venv does not have the locked stix2 dependency");
        return;
    }

    let pool = pool();
    plugin_orchestrator::register_stix_interop_tool(&pool).unwrap();
    let bundle = json!({
        "type": "bundle",
        "id": "bundle--00000000-0000-4000-8000-000000000011",
        "objects": [
            {
                "type": "identity",
                "spec_version": "2.1",
                "id": "identity--00000000-0000-4000-8000-000000000012",
                "created": "2025-01-01T00:00:00.000Z",
                "modified": "2025-01-01T00:00:00.000Z",
                "name": "Example Organization",
                "identity_class": "organization"
            },
            {
                "type": "attack-pattern",
                "spec_version": "2.1",
                "id": "attack-pattern--00000000-0000-4000-8000-000000000013",
                "created": "2025-01-01T00:00:00.000Z",
                "modified": "2025-01-01T00:00:00.000Z",
                "name": "Example Technique",
                "external_references": [{
                    "source_name": "mitre-attack",
                    "external_id": "T1000"
                }],
                "x_mitre_domains": ["enterprise-attack"]
            },
            {
                "type": "relationship",
                "spec_version": "2.1",
                "id": "relationship--00000000-0000-4000-8000-000000000014",
                "created": "2025-01-01T00:00:00.000Z",
                "modified": "2025-01-01T00:00:00.000Z",
                "relationship_type": "uses",
                "source_ref": "identity--00000000-0000-4000-8000-000000000012",
                "target_ref": "attack-pattern--00000000-0000-4000-8000-000000000013"
            }
        ]
    });

    let imported = plugin_orchestrator::run_stix_interop_tool(
        &pool,
        &json!({"op": "import", "bundle_json": bundle.to_string()}),
    )
    .unwrap();
    assert_eq!(imported["object_count"], 3);
    assert_eq!(imported["relationship_count"], 1);
    assert_eq!(imported["unresolved_relationship_refs"], json!([]));
    assert_eq!(imported["write_performed"], false);

    let exported = plugin_orchestrator::run_stix_interop_tool(
        &pool,
        &json!({"op": "export", "objects": imported["objects"]}),
    )
    .unwrap();
    assert_eq!(exported["object_count"], 3);
    assert_eq!(exported["spec_version"], "2.1");
    assert_eq!(exported["write_performed"], false);

    let roundtrip = plugin_orchestrator::run_stix_interop_tool(
        &pool,
        &json!({"op": "import", "bundle_json": exported["bundle_json"]}),
    )
    .unwrap();
    assert_eq!(roundtrip["object_count"], 3);
    assert_eq!(roundtrip["relationship_count"], 1);

    let tool_runs: i64 = pool
        .with_conn(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM tool_run WHERE tool_id = ?1",
                ["rip.knowledge.stix.interop"],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(tool_runs, 3);
}

#[test]
fn source_rights_are_checked_before_a_toolrun_is_submitted() {
    if !worker_ready() {
        eprintln!("SKIP: project Python venv does not have the locked stix2 dependency");
        return;
    }

    let pool = pool();
    let manifest = attack_manifest();
    register_tool(&pool);
    let package_dir = TempDir::new();
    let error = plugin_orchestrator::ingest_knowledge_source(
        &pool,
        &manifest,
        package_dir.path(),
        &plugin_runtime::IngestOptions::default(),
    )
    .unwrap_err();
    assert_eq!(error.code, "source_rights_unreviewed");
    assert_eq!(toolrun_count(&pool), 0);

    let sync_report = plugin_orchestrator::sync_knowledge_source(
        &pool,
        &manifest,
        package_dir.path(),
        &plugin_runtime::SyncOptions {
            retries: 0,
            ..plugin_runtime::SyncOptions::default()
        },
    )
    .unwrap();
    assert!(!sync_report.ok);
    assert_eq!(
        sync_report.attempts[0].error_code.as_deref(),
        Some("source_rights_unreviewed")
    );
    assert_eq!(toolrun_count(&pool), 0);
}

#[test]
fn decoder_manifest_upgrade_is_versioned_and_unknown_drift_stays_blocked() {
    let pool = pool();
    let mut legacy = serde_json::from_slice::<Value>(
        &fs::read(repo_root().join("manifests/tools/rip.knowledge.stix.decode.json")).unwrap(),
    )
    .unwrap();
    legacy["version"] = json!("0.1.0");
    legacy["output_schema"]["required"] =
        json!(["source_sha256", "source_bytes", "object_count", "objects"]);
    legacy["output_schema"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("graph_objects");
    legacy["examples"][0]["output_hint"]
        .as_object_mut()
        .unwrap()
        .remove("graph_objects");
    Registry::open(pool.clone()).register(&legacy).unwrap();

    plugin_orchestrator::register_stix_decoder_tool(&pool).unwrap();
    let detail = Registry::open(pool)
        .query("rip.knowledge.stix.decode")
        .unwrap();
    assert_eq!(detail.current_version.as_deref(), Some("0.1.2"));
    assert!(detail
        .versions
        .iter()
        .any(|version| { version.version == "0.1.0" && version.status == "superseded" }));
    assert!(detail
        .versions
        .iter()
        .any(|version| { version.version == "0.1.2" && version.status == "current" }));
}

#[test]
fn attack_stix_graph_projection_refuses_missing_rights_before_opening_graph_database() {
    let pool = pool();
    let error = plugin_orchestrator::project_pinned_attack_stix_graph_candidates(&pool)
        .expect_err("no source rights decision must block graph projection");
    assert_eq!(error.code, "source_rights_unreviewed");
}

#[test]
fn pinned_attack_bundle_projects_real_relationships_to_isolated_postgres_candidates() {
    if !worker_ready() {
        eprintln!("SKIP: project Python venv does not have the locked stix2 dependency");
        return;
    }
    let Ok(dsn) = std::env::var("RP_TEST_PG_DSN") else {
        eprintln!("SKIP: RP_TEST_PG_DSN is not set; never project ATT&CK into a default database from tests");
        return;
    };

    let pg_pool = intel_db::open_pool(&intel_db::PgConfig {
        dsn,
        max_connections: 4,
    })
    .unwrap();
    let mut pg_conn = pg_pool.get().unwrap();
    intel_db::run_migrations(&mut pg_conn).unwrap();
    drop(pg_conn);

    let runtime_pool = pool();
    let manifest = attack_manifest();
    register_tool(&runtime_pool);
    approve_rights(&runtime_pool, &manifest);

    // The wrapper uses RP_PG_DSN; the test harness sets it to the same disposable
    // RP_TEST_PG_DSN used above. The production/default DSN is never consulted.
    let first =
        plugin_orchestrator::project_pinned_attack_stix_graph_candidates(&runtime_pool).unwrap();
    assert_eq!(first["rights_scope"], "metadata_only");
    assert_eq!(first["relation_review_status"], "CANDIDATE");
    assert_eq!(first["write_performed"], true);
    assert_eq!(first["mapped_entities"], 2767);
    assert_eq!(first["unresolved_endpoints"], 0);
    assert_eq!(first["unsupported_relationships"], 0);
    assert_eq!(first["inactive_endpoint_relationships_skipped"], 159);
    let first_relation_total = first["candidate_relations_created"].as_u64().unwrap()
        + first["candidate_relations_reused"].as_u64().unwrap();
    assert_eq!(first_relation_total, 21_663);
    assert!(
        first["revoked_or_deprecated_objects_skipped"]
            .as_u64()
            .unwrap()
            > 0
    );

    let second =
        plugin_orchestrator::project_pinned_attack_stix_graph_candidates(&runtime_pool).unwrap();
    assert_eq!(second["candidate_relations_created"], 0);
    assert_eq!(second["candidate_relations_reused"], first_relation_total);
    assert_eq!(second["evidence_links_created"], 0);
    println!("ATT&CK graph projection first={first} second={second}");

    let relation_count: i64 = pg_pool
        .get()
        .unwrap()
        .query_one(
            "SELECT COUNT(*) FROM knowledge_relations
         WHERE relation_source='stix2.1:knowledge.attack-stix:0.1.2'",
            &[],
        )
        .unwrap()
        .get(0);
    let evidence_count: i64 = pg_pool
        .get()
        .unwrap()
        .query_one(
            "SELECT COUNT(*) FROM knowledge_relation_evidence re
         JOIN knowledge_relations r USING (relation_id)
         WHERE r.relation_source='stix2.1:knowledge.attack-stix:0.1.2'",
            &[],
        )
        .unwrap()
        .get(0);
    let approved_count: i64 = pg_pool
        .get()
        .unwrap()
        .query_one(
            "SELECT COUNT(*) FROM knowledge_relations
         WHERE relation_source='stix2.1:knowledge.attack-stix:0.1.2'
           AND review_status='APPROVED'",
            &[],
        )
        .unwrap()
        .get(0);
    assert_eq!(relation_count as u64, first_relation_total);
    // Multiple STIX relationship objects may support the same typed RIP edge,
    // so Evidence links can legitimately outnumber distinct relation rows.
    assert!(evidence_count >= relation_count);
    assert_eq!(approved_count, 0);
}
