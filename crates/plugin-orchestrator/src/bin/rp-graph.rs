//! rp-graph — operator CLI for the rights-gated STIX/ATT&CK knowledge graph.
//!
//! The ATT&CK graph projection in `plugin_orchestrator` was only reachable from
//! tests, which meant the production graph database could never actually be
//! seeded through a governed path. This binary is that path: it exposes the
//! same approval → decode → project pipeline as four explicit steps so an
//! operator can record a source-rights decision, verify it, ingest the catalog
//! and project the metadata-only graph without writing SQL by hand.
//!
//! Every step re-checks the source-rights record. Projection additionally uses
//! the pinned decoder ToolRun (exact source commit + SHA-256), so a modified
//! local bundle cannot be projected under an approval that was granted for a
//! different commit.
//!
//! Usage (all relative paths resolve against the working directory):
//!
//! ~~~bash
//! rp-graph rights-set  --db migrations/platform.db --manifest manifests/plugins/knowledge.attack-stix.json \
//!                      --reviewer user:ops --reason '...' --evidence-url https://... --evidence-sha256 <64 hex> \
//!                      --attribution-text 'MITRE ATT&CK'
//! rp-graph rights-show --db migrations/platform.db --manifest manifests/plugins/knowledge.attack-stix.json
//! rp-graph ingest      --db migrations/platform.db --manifest manifests/plugins/knowledge.attack-stix.json \
//!                      [--package target/attack-stix-package]
//! rp-graph project     --db migrations/platform.db        # needs RP_PG_DSN
//! rp-graph export      --db migrations/platform.db --out bundle.json   # needs RP_PG_DSN
//! ~~~
//!
//! Red line: the ATT&CK plugin manifest is compiled in, so this cannot be
//! pointed at an arbitrary source; only the rights decision and the target
//! databases are operator inputs.

use std::path::{Path, PathBuf};
use std::time::Duration;

use database::{DbPath, Pool, PoolConfig};
use plugin_runtime::source_rights::{
    set_source_rights, source_rights, RightsDecision, RightsStatus, SourceRightsRecord,
    StorageScope,
};
use serde_json::{json, Value};

const ATTACK_STIX_PLUGIN_MANIFEST: &str =
    include_str!("../../../../manifests/plugins/knowledge.attack-stix.json");

fn die(code: &str, message: impl Into<String>) -> ! {
    eprintln!(
        "{}",
        json!({"code": code, "message": message.into(), "ok": false})
    );
    std::process::exit(1);
}

fn usage_text() -> &'static str {
    "usage: rp-graph <command> [options]\n\
     \n\
     commands:\n\
     \x20 rights-set  --db PATH --manifest FILE --reviewer ID --reason TEXT\n\
     \x20             --evidence-url URL --evidence-sha256 HEX\n\
     \x20             [--license ID] [--scope metadata_only|full_text] [--attribution-text TEXT]\n\
     \x20 rights-show --db PATH --manifest FILE\n\
     \x20 ingest      --db PATH --manifest FILE [--package DIR] [--dry-run]\n\
     \x20 project     --db PATH\n\
     \x20 export      --db PATH [--source SYSTEM] [--limit N] [--out FILE]\n\
     \x20 manifest    --manifest FILE\n\
     \n\
     exit: ok=0, runtime refusal=1, usage error=2"
}

fn usage() -> ! {
    eprintln!("{}", usage_text());
    std::process::exit(2);
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn require(args: &[String], flag: &str) -> String {
    match flag_value(args, flag) {
        Some(value) if !value.trim().is_empty() => value,
        Some(_) => die("usage", format!("{flag} must not be empty")),
        None => die("usage", format!("missing required {flag}")),
    }
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|arg| arg == flag)
}

fn open_pool(path: &str, readonly: bool) -> Pool {
    let config = if readonly {
        PoolConfig {
            path: DbPath::File(PathBuf::from(path)),
            readonly: true,
            max_connections: 1,
            busy_timeout: Duration::from_secs(10),
        }
    } else {
        let mut config = PoolConfig::writable_file(PathBuf::from(path));
        config.max_connections = 1;
        config.busy_timeout = Duration::from_secs(30);
        config
    };
    Pool::open(config).unwrap_or_else(|error| die("db_open_failed", error.to_string()))
}

/// Apply pending SQLite migrations so the operator never runs a command against
/// a schema older than the binary.
fn ensure_schema(pool: &Pool) {
    let migrations = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    database::migrate(pool, &migrations)
        .unwrap_or_else(|error| die("migrate_failed", error.to_string()));
}

fn load_manifest(path: &str) -> Value {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| die("manifest_unreadable", format!("{path}: {error}")));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| die("manifest_invalid", format!("{path}: {error}")))
}

fn package_dir_from(manifest: &Value) -> PathBuf {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let relative = manifest["source"]["path"]
        .as_str()
        .unwrap_or_else(|| die("manifest_invalid", "source.path is missing"));
    repo.join(relative)
}

fn rights_record_json(record: &SourceRightsRecord) -> Value {
    json!({
        "source_url": record.source_url,
        "source_commit": record.source_commit,
        "rights_status": record.rights_status,
        "storage_scope": record.storage_scope,
        "license_identifier": record.license_identifier,
        "attribution_required": record.attribution_required,
        "attribution_text": record.attribution_text,
        "reviewer": record.reviewer,
        "reason": record.reason,
        "reviewed_at": record.reviewed_at,
    })
}

fn manifest_facts(manifest: &Value) -> (String, String, String, String, Option<String>) {
    let plugin_id = manifest["id"]
        .as_str()
        .unwrap_or_else(|| die("manifest_invalid", "id is missing"))
        .to_string();
    let plugin_version = manifest["version"]
        .as_str()
        .unwrap_or_else(|| die("manifest_invalid", "version is missing"))
        .to_string();
    let source_url = manifest["source"]["path"]
        .as_str()
        .unwrap_or_else(|| die("manifest_invalid", "source.path is missing"))
        .to_string();
    let license = manifest["license"]
        .as_str()
        .unwrap_or_else(|| die("manifest_invalid", "license is missing"))
        .to_string();
    let source_commit = manifest
        .pointer("/capabilities/0/provides/kinds/catalog_entry/source_commit")
        .and_then(Value::as_str)
        .map(str::to_string);
    (
        plugin_id,
        plugin_version,
        source_url,
        license,
        source_commit,
    )
}

fn cmd_rights_set(args: &[String]) -> Value {
    let db = require(args, "--db");
    let manifest_path = require(args, "--manifest");
    let manifest = load_manifest(&manifest_path);
    let (plugin_id, plugin_version, source_url, license, source_commit) = manifest_facts(&manifest);

    let license_identifier = flag_value(args, "--license").unwrap_or_else(|| license.clone());
    if license_identifier != license {
        die(
            "license_mismatch",
            format!(
                "--license {license_identifier:?} differs from the manifest license {license:?}; \
                 the projection would refuse this record"
            ),
        );
    }
    let scope_raw = flag_value(args, "--scope").unwrap_or_else(|| "metadata_only".to_string());
    let storage_scope = match scope_raw.as_str() {
        "metadata_only" => StorageScope::MetadataOnly,
        "full_text" => StorageScope::FullText,
        "none" => die(
            "scope_invalid",
            "an APPROVED decision requires a non-none storage scope",
        ),
        other => die("scope_invalid", format!("unknown --scope {other:?}")),
    };
    let decision = RightsDecision {
        status: RightsStatus::Approved,
        license_identifier,
        evidence_url: require(args, "--evidence-url"),
        evidence_sha256: require(args, "--evidence-sha256"),
        storage_scope,
        attribution_required: true,
        attribution_text: Some(require(args, "--attribution-text")),
        reviewer: require(args, "--reviewer"),
        reason: require(args, "--reason"),
    };

    let pool = open_pool(&db, false);
    ensure_schema(&pool);
    let audit = audit_engine::AuditEngine::new(pool.clone());
    let record = set_source_rights(
        &pool,
        &audit,
        &plugin_id,
        &plugin_version,
        &source_url,
        source_commit.as_deref(),
        &decision,
    )
    .unwrap_or_else(|error| die(&error.code, error.message));
    json!({"ok": true, "command": "rights-set", "plugin_id": plugin_id, "plugin_version": plugin_version, "rights": rights_record_json(&record)})
}

fn cmd_rights_show(args: &[String]) -> Value {
    let db = require(args, "--db");
    let manifest_path = require(args, "--manifest");
    let manifest = load_manifest(&manifest_path);
    let (plugin_id, plugin_version, source_url, _, source_commit) = manifest_facts(&manifest);
    let pool = open_pool(&db, true);
    let record = source_rights(
        &pool,
        &plugin_id,
        &plugin_version,
        &source_url,
        source_commit.as_deref(),
    )
    .unwrap_or_else(|error| die(&error.code, error.message));
    match record {
        Some(record) => {
            json!({"ok": true, "command": "rights-show", "plugin_id": plugin_id, "plugin_version": plugin_version, "rights": rights_record_json(&record)})
        }
        None => {
            json!({"ok": false, "command": "rights-show", "plugin_id": plugin_id, "plugin_version": plugin_version, "rights": Value::Null, "code": "unreviewed"})
        }
    }
}

fn cmd_ingest(args: &[String]) -> Value {
    let db = require(args, "--db");
    let manifest_path = require(args, "--manifest");
    let manifest = load_manifest(&manifest_path);
    let dry_run = has_flag(args, "--dry-run");
    let package_dir = match flag_value(args, "--package") {
        Some(path) => PathBuf::from(path),
        None => package_dir_from(&manifest),
    };
    if !package_dir.is_dir() {
        die(
            "package_unavailable",
            format!(
                "pinned package dir {} is not a directory",
                package_dir.display()
            ),
        );
    }
    let pool = open_pool(&db, false);
    ensure_schema(&pool);
    let report = plugin_orchestrator::ingest_knowledge_source(
        &pool,
        &manifest,
        &package_dir,
        &plugin_runtime::IngestOptions {
            dry_run,
            ..Default::default()
        },
    )
    .unwrap_or_else(|error| die(&error.code, error.message));
    serde_json::to_value(&report).unwrap_or_else(|error| die("report_invalid", error.to_string()))
}

fn cmd_project(args: &[String]) -> Value {
    let db = require(args, "--db");
    if std::env::var("RP_PG_DSN").is_err() {
        die(
            "pg_dsn_missing",
            "RP_PG_DSN is not set; refusing to project into an implicit default database",
        );
    }
    let pool = open_pool(&db, false);
    ensure_schema(&pool);
    plugin_orchestrator::project_pinned_attack_stix_graph_candidates(&pool)
        .unwrap_or_else(|error| die(&error.code, error.message))
}

/// 把**已批准**的图谱切片导出成经 OASIS stix2 校验的 STIX 2.1 Bundle。
///
/// 两步是分开的，因为失败信号不同：`export_approved_stix_objects` 只做语义
/// 装配（哪些节点、哪条边、方向怎么还原），`rip.knowledge.stix.interop` 的
/// export 分支做规范校验（它会不会被 STIX 消费方接受）。装配错和不合规是
/// 两类问题，混在一起就无法判断该改映射还是该改格式。
fn cmd_export(args: &[String]) -> Value {
    let db = require(args, "--db");
    if std::env::var("RP_PG_DSN").is_err() {
        die(
            "pg_dsn_missing",
            "RP_PG_DSN is not set; refusing to export from an implicit default database",
        );
    }
    let source = flag_value(args, "--source");
    let limit: u32 = flag_value(args, "--limit")
        .map(|value| {
            value
                .parse::<u32>()
                .unwrap_or_else(|_| die("usage", "--limit must be a positive integer"))
        })
        .unwrap_or(5_000);
    let out_path = flag_value(args, "--out");

    let pg_cfg = intel_db::PgConfig::default();
    let pg_pool = intel_db::open_pool(&pg_cfg)
        .unwrap_or_else(|error| die("pg_connect_failed", error.to_string()));
    let (objects, report) =
        intel_db::knowledge_graph::export_approved_stix_objects(&pg_pool, source.as_deref(), limit)
            .unwrap_or_else(|error| die("export_read_failed", error.to_string()));

    // 没有已批准的边就没有可导出的图谱。这不是错误，是状态——明确说清楚，
    // 不要吐一个空 Bundle 让下游以为"导出成功但内容为空"。
    if objects.is_empty() {
        return json!({
            "ok": true,
            "command": "export",
            "source_system": source,
            "objects": 0,
            "report": report,
            "bundle_written": false,
            "note": "no APPROVED relations matched; the graph has nothing an operator has \
                     asserted, so nothing is exported. Approve a source and a relation first.",
        });
    }

    // 交给真实 ToolRun 做 STIX 2.1 合规校验。
    let registry_pool = open_pool(&db, false);
    ensure_schema(&registry_pool);
    let export_result = plugin_orchestrator::run_stix_interop_tool(
        &registry_pool,
        &json!({
            "op": "export",
            "objects": objects,
        }),
    )
    .unwrap_or_else(|error| die(&error.code, error.message));

    let bundle_json = export_result["bundle_json"]
        .as_str()
        .unwrap_or_else(|| {
            die(
                "export_result_invalid",
                "ToolRun did not return bundle_json",
            )
        })
        .to_string();
    let mut output = json!({
        "ok": true,
        "command": "export",
        "source_system": source,
        "objects": report.entities + report.relationships,
        "report": report,
        "bundle_sha256": export_result["bundle_sha256"],
        "semantic_sha256": export_result["semantic_sha256"],
        "bundle_id": export_result["bundle_id"],
        "object_count": export_result["object_count"],
        "object_type_counts": export_result["object_type_counts"],
        "bundle_written": false,
    });
    if let Some(path) = out_path {
        std::fs::write(&path, bundle_json.as_bytes())
            .unwrap_or_else(|error| die("export_write_failed", format!("{path}: {error}")));
        output["bundle_written"] = Value::Bool(true);
        output["bundle_path"] = Value::String(path);
    } else {
        // 不写文件时把 Bundle 本体也吐出来，方便管道处理；写文件时省略，
        // 免得同一份数据在 stdout 和磁盘各存一遍。
        output["bundle_json"] = Value::String(bundle_json);
    }
    output
}

fn cmd_manifest(args: &[String]) -> Value {
    let manifest_path = require(args, "--manifest");
    let manifest = load_manifest(&manifest_path);
    let (plugin_id, plugin_version, source_url, license, source_commit) = manifest_facts(&manifest);
    json!({
        "ok": true,
        "command": "manifest",
        "plugin_id": plugin_id,
        "plugin_version": plugin_version,
        "source_url": source_url,
        "license": license,
        "source_commit": source_commit,
        "pinned_manifest_id": serde_json::from_str::<Value>(ATTACK_STIX_PLUGIN_MANIFEST)
            .map(|value| value["id"].clone())
            .unwrap_or(Value::Null),
    })
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() || argv[0] == "--help" || argv[0] == "-h" || argv[0] == "help" {
        println!("{}", usage_text());
        return;
    }
    let command = argv[0].clone();
    let rest = &argv[1..];
    let output = match command.as_str() {
        "rights-set" => cmd_rights_set(rest),
        "rights-show" => cmd_rights_show(rest),
        "ingest" => cmd_ingest(rest),
        "project" => cmd_project(rest),
        "export" => cmd_export(rest),
        "manifest" => cmd_manifest(rest),
        _ => usage(),
    };
    println!(
        "{}",
        serde_json::to_string(&output)
            .unwrap_or_else(|error| die("output_invalid", error.to_string()))
    );
}
