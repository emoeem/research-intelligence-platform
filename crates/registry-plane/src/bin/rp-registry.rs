//! `rp-registry` —— 注册面命令行（F3，方案 §8.4 / §11.1 第 13 项）。
//!
//! 风格与 `rp-tool` 一致（`crates/tool-registry/src/bin/rp-tool.rs`）：
//! 不引 clap、手写 flag 解析、成功输出单行 JSON、`die` 退出 1、用法错退出 2、
//! `--help` 退出 0。这样两只 CLI 的调用方（脚本/探针/CI）可以共用同一套
//! 解析惯例。
//!
//! 子命令：
//! - `validate`  校验清单（契约 + content_hash 复算），不写库
//! - `register`  新增注册项
//! - `upgrade`   升版本（自动 supersedes 上一版）
//! - `retire`    下线（lifecycle → RETIRED）
//! - `rollout`   启停与灰度
//! - `list`      列出注册项
//! - `get`       取单条
//! - `audit`     按时间列注册面变更
//! - `reconcile` 清单 ↔ 注册面 ↔ 原表对账（`--derive` 才写库）
//! - `contract-test` 登记/执行契约测试锚点
//! - `export`    导出注册面快照（回滚留档用）

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use database::{Pool, PoolConfig};
use registry_plane::contract::repo_root;
use registry_plane::model::RolloutStage;
use registry_plane::reconcile::{self, ReconcileOptions};
use registry_plane::store::{self, AuditQuery, RegistryPlane};
use registry_plane::RegistryError;
use serde_json::Value as JsonValue;

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match run(&argv) {
        Ok(code) => ExitCode::from(code as u8),
        Err(CliError::Usage(msg)) => {
            eprintln!("{msg}");
            eprintln!();
            usage();
            ExitCode::from(2)
        }
        Err(CliError::Fail(code, msg)) => {
            eprintln!("{msg}");
            ExitCode::from(code as u8)
        }
    }
}

enum CliError {
    Usage(String),
    Fail(i32, String),
}

impl From<RegistryError> for CliError {
    fn from(e: RegistryError) -> Self {
        CliError::Fail(1, e.to_string())
    }
}

impl From<database::DbError> for CliError {
    fn from(e: database::DbError) -> Self {
        CliError::Fail(1, format!("db: {e}"))
    }
}

/// `Pool::with_conn` / `with_tx` 要求 `DbError: From<E>`，而 `database` 不能
/// 反向依赖本 crate（会成环），所以把领域错误在这里降级成 `DbError::Validation`
/// 承载——消息原样保留，CLI 侧再统一按字符串输出。
fn as_db(e: RegistryError) -> database::DbError {
    database::DbError::Validation(e.to_string())
}

fn usage() {
    eprintln!(
        "rp-registry —— RIP 统一注册面（九类注册项的注册 / 灰度 / 审计 / 对账）

用法:
  rp-registry <subcommand> [flags]

子命令:
  validate       --manifest PATH [--db DB]
  register       --manifest PATH --db DB [--actor A] [--correlation C]
  upgrade        --manifest PATH --db DB [--actor A] [--correlation C]
  retire         --entry ENTRY_ID --db DB --reason R [--actor A]
  rollout        --entry ENTRY_ID --db DB --stage S [--percent N] --reason R [--actor A]
  list           --db DB [--kind K] [--lifecycle L] [--stage S] [--format json|table]
  get            --entry ENTRY_ID --db DB [--format json|table]
  audit          --db DB [--since ISO] [--to ISO] [--kind K] [--entry E] [--action A]
                 [--actor A] [--limit N] [--include-trigger] [--format json|table]
  reconcile      --db DB [--derive] [--strict] [--include-legacy] [--format json|table]
  contract-test  --manifest PATH --db DB [--run]
  export         --db DB [--format json]

全局:
  --root PATH         仓库根（缺省 RP_REPO_ROOT，再缺省编译期 ../..）
  --migrations-dir P  迁移目录（缺省 <root>/migrations）
  -h, --help          打印本帮助

退出码: 0 成功 / 1 业务失败（契约不过、版本冲突、有缺口）/ 2 用法错误"
    );
}

fn run(argv: &[String]) -> Result<i32, CliError> {
    if argv.is_empty() {
        usage();
        return Err(CliError::Usage("缺少子命令".into()));
    }
    if matches!(argv[0].as_str(), "-h" | "--help") {
        usage();
        return Ok(0);
    }
    let cmd = argv[0].as_str();
    let rest = &argv[1..];
    if rest.iter().any(|a| a == "-h" || a == "--help") {
        usage();
        return Ok(0);
    }

    let root = flag_value(rest, "--root")
        .map(PathBuf::from)
        .unwrap_or_else(repo_root);
    let migrations = flag_value(rest, "--migrations-dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("migrations"));

    match cmd {
        "validate" => cmd_validate(&root, rest),
        "register" => cmd_register(&root, &migrations, rest, false),
        "upgrade" => cmd_register(&root, &migrations, rest, true),
        "retire" => cmd_retire(&root, &migrations, rest),
        "rollout" => cmd_rollout(&root, &migrations, rest),
        "list" => cmd_list(&migrations, rest),
        "get" => cmd_get(&migrations, rest),
        "audit" => cmd_audit(&migrations, rest),
        "reconcile" => cmd_reconcile(&root, &migrations, rest),
        "contract-test" => cmd_contract_test(&root, &migrations, rest),
        "export" => cmd_export(&migrations, rest),
        other => Err(CliError::Usage(format!("未知子命令 `{other}`"))),
    }
}

// ---------------------------------------------------------------- 子命令

fn cmd_validate(root: &Path, rest: &[String]) -> Result<i32, CliError> {
    let manifest = require_flag(rest, "--manifest")?;
    let plane = RegistryPlane::open(root)?;
    let entry = plane.validate_manifest(Path::new(&manifest))?;
    let out = serde_json::json!({
        "command": "validate",
        "entry_id": entry.entry_id,
        "kind": entry.kind.as_str(),
        "entry_key": entry.entry_key,
        "version": entry.version,
        "authority": entry.authority.as_str(),
        "lifecycle": entry.lifecycle.as_str(),
        "content_hash": entry.content_hash,
        "contract_ok": true,
    });
    println!("{out}");
    Ok(0)
}

fn cmd_register(
    root: &Path,
    migrations: &Path,
    rest: &[String],
    upgrade: bool,
) -> Result<i32, CliError> {
    let manifest = require_flag(rest, "--manifest")?;
    let db = require_flag(rest, "--db")?;
    let actor = flag_value(rest, "--actor").unwrap_or_else(|| "registry-plane".into());
    let correlation = flag_value(rest, "--correlation");

    let plane = RegistryPlane::open(root)?;
    let entry = plane.validate_manifest(Path::new(&manifest))?;
    let pool = open_writable(&db, migrations)?;

    let write = pool.with_tx(|conn| {
        if upgrade {
            plane.upgrade(conn, entry.clone(), &actor, correlation.as_deref())
        } else {
            plane.register_with_audit(conn, entry.clone(), &actor, correlation.as_deref())
        }
        .map_err(as_db)
    })?;

    let out = serde_json::json!({
        "command": if upgrade { "upgrade" } else { "register" },
        "entry_id": write.entry_id,
        "action": write.action,
        "lifecycle": write.lifecycle,
        "rollout_stage": write.rollout_stage,
        "rollout_percent": write.rollout_percent,
        "audit_event_id": write.audit_event_id,
        "actor": actor,
    });
    println!("{out}");
    Ok(0)
}

fn cmd_retire(root: &Path, migrations: &Path, rest: &[String]) -> Result<i32, CliError> {
    let entry_id = require_flag(rest, "--entry")?;
    let db = require_flag(rest, "--db")?;
    let reason = require_flag(rest, "--reason")?;
    let actor = flag_value(rest, "--actor").unwrap_or_else(|| "registry-plane".into());
    let correlation = flag_value(rest, "--correlation");

    let plane = RegistryPlane::open(root)?;
    let pool = open_writable(&db, migrations)?;
    let write = pool.with_tx(|conn| {
        plane
            .retire(conn, &entry_id, &actor, &reason, correlation.as_deref())
            .map_err(as_db)
    })?;
    println!(
        "{}",
        serde_json::json!({
            "command": "retire",
            "entry_id": write.entry_id,
            "action": write.action,
            "lifecycle": write.lifecycle,
            "rollout_stage": write.rollout_stage,
            "audit_event_id": write.audit_event_id,
        })
    );
    Ok(0)
}

fn cmd_rollout(root: &Path, migrations: &Path, rest: &[String]) -> Result<i32, CliError> {
    let entry_id = require_flag(rest, "--entry")?;
    let db = require_flag(rest, "--db")?;
    let stage_s = require_flag(rest, "--stage")?;
    let reason = require_flag(rest, "--reason")?;
    let stage = RolloutStage::parse(&stage_s)?;
    let percent = match flag_value(rest, "--percent") {
        Some(v) => v
            .parse::<i64>()
            .map_err(|_| CliError::Usage(format!("--percent 需要整数，收到 `{v}`")))?,
        None => match stage {
            RolloutStage::On => 100,
            RolloutStage::Off | RolloutStage::Retired => 0,
            _ => 0,
        },
    };
    let actor = flag_value(rest, "--actor").unwrap_or_else(|| "registry-plane".into());

    let plane = RegistryPlane::open(root)?;
    let pool = open_writable(&db, migrations)?;
    let write = pool.with_tx(|conn| {
        plane
            .set_rollout(
                conn,
                registry_plane::store::RolloutChange {
                    entry_id: &entry_id,
                    stage,
                    percent,
                    reason: &reason,
                    actor: &actor,
                    correlation_id: None,
                },
            )
            .map_err(as_db)
    })?;
    println!(
        "{}",
        serde_json::json!({
            "command": "rollout",
            "entry_id": write.entry_id,
            "action": write.action,
            "rollout_stage": write.rollout_stage,
            "rollout_percent": write.rollout_percent,
            "audit_event_id": write.audit_event_id,
        })
    );
    Ok(0)
}

fn cmd_list(_migrations: &Path, rest: &[String]) -> Result<i32, CliError> {
    let db = require_flag(rest, "--db")?;
    let kind = flag_value(rest, "--kind");
    let lifecycle = flag_value(rest, "--lifecycle");
    let stage = flag_value(rest, "--stage");
    let format = flag_value(rest, "--format").unwrap_or_else(|| "json".into());

    let pool = open_readonly(&db)?;
    let entries = pool.with_conn(|conn| {
        store::list_entries(
            conn,
            kind.as_deref(),
            lifecycle.as_deref(),
            stage.as_deref(),
        )
        .map_err(as_db)
    })?;

    match format.as_str() {
        "table" => {
            println!(
                "{:<14} {:<24} {:<9} {:<10} {:<8} {:<7}",
                "KIND", "ENTRY_KEY", "VERSION", "LIFECYCLE", "STAGE", "PERCENT"
            );
            for e in &entries {
                println!(
                    "{:<14} {:<24} {:<9} {:<10} {:<8} {:<7}",
                    e.kind.as_str(),
                    e.entry_key,
                    e.version,
                    e.lifecycle.as_str(),
                    e.rollout_stage.as_str(),
                    e.rollout_percent
                );
            }
            println!("-- {} 条", entries.len());
        }
        _ => {
            let rows: Vec<JsonValue> = entries.iter().map(entry_json).collect();
            println!(
                "{}",
                serde_json::json!({"command": "list", "count": rows.len(), "entries": rows})
            );
        }
    }
    Ok(0)
}

fn cmd_get(_migrations: &Path, rest: &[String]) -> Result<i32, CliError> {
    let entry_id = require_flag(rest, "--entry")?;
    let db = require_flag(rest, "--db")?;
    let pool = open_readonly(&db)?;
    let entry = pool
        .with_conn(|conn| store::load_entry(conn, &entry_id).map_err(as_db))?
        .ok_or_else(|| CliError::Fail(1, format!("not found: registry_entry `{entry_id}`")))?;
    println!(
        "{}",
        serde_json::json!({"command": "get", "entry": entry_json(&entry)})
    );
    Ok(0)
}

fn cmd_audit(_migrations: &Path, rest: &[String]) -> Result<i32, CliError> {
    let db = require_flag(rest, "--db")?;
    let mut q = AuditQuery::recent();
    q.kind = flag_value(rest, "--kind");
    q.entry = flag_value(rest, "--entry");
    q.action = flag_value(rest, "--action");
    q.actor = flag_value(rest, "--actor");
    q.since = flag_value(rest, "--since");
    q.until = flag_value(rest, "--to");
    q.include_trigger = rest.iter().any(|a| a == "--include-trigger");
    if let Some(v) = flag_value(rest, "--limit") {
        q.limit = v
            .parse()
            .map_err(|_| CliError::Usage(format!("--limit 需要整数，收到 `{v}`")))?;
    }
    let format = flag_value(rest, "--format").unwrap_or_else(|| "json".into());

    let pool = open_readonly(&db)?;
    let rows = pool.with_conn(|conn| store::query_audit(conn, &q).map_err(as_db))?;

    match format.as_str() {
        "table" => {
            println!("{:<26} {:<20} {:<18} ENTRY", "TS", "ACTOR", "ACTION");
            for r in &rows {
                println!(
                    "{:<26} {:<20} {:<18} {}",
                    r.ts,
                    r.actor,
                    r.action,
                    r.entity_id.clone().unwrap_or_default()
                );
            }
            println!("-- {} 条", rows.len());
        }
        _ => {
            let items: Vec<JsonValue> = rows
                .iter()
                .map(|r| {
                    serde_json::json!({
                        "event_id": r.event_id,
                        "ts": r.ts,
                        "actor": r.actor,
                        "action": r.action,
                        "entry_id": r.entity_id,
                        "source_system": r.source_system,
                        "detail": r.detail,
                    })
                })
                .collect();
            println!(
                "{}",
                serde_json::json!({"command": "audit", "count": items.len(), "events": items})
            );
        }
    }
    Ok(0)
}

fn cmd_reconcile(root: &Path, migrations: &Path, rest: &[String]) -> Result<i32, CliError> {
    let db = require_flag(rest, "--db")?;
    let strict = rest.iter().any(|a| a == "--strict");
    let derive = rest.iter().any(|a| a == "--derive");
    let include_legacy = rest.iter().any(|a| a == "--include-legacy");
    let owner_check = rest.iter().any(|a| a == "--owner-check");
    let format = flag_value(rest, "--format").unwrap_or_else(|| "json".into());

    let plane = RegistryPlane::open(root)?;
    let pool = if derive {
        open_writable(&db, migrations)?
    } else {
        open_readonly(&db)?
    };
    let mut opt = ReconcileOptions::new(root);
    opt.derive = derive;
    opt.include_legacy = include_legacy;
    opt.owner_check = owner_check;

    let report = if derive {
        pool.with_tx(|conn| reconcile::reconcile(conn, plane.schema(), &opt).map_err(as_db))?
    } else {
        pool.with_conn(|conn| reconcile::reconcile(conn, plane.schema(), &opt).map_err(as_db))?
    };

    match format.as_str() {
        "table" => {
            for d in &report.drifts {
                println!(
                    "{:<16} {:<12} {:<28} {}",
                    format!("{:?}", d.kind).to_uppercase(),
                    d.domain,
                    d.entry_key,
                    d.message
                );
            }
            println!(
                "-- {} 条缺口，派生 {}，跳过 {}",
                report.drifts.len(),
                report.derived,
                report.skipped
            );
        }
        _ => println!(
            "{}",
            serde_json::json!({
                "command": "reconcile",
                "strict": strict,
                "derive": derive,
                "clean": report.is_clean(),
                "has_missing": report.has_missing(),
                "derived": report.derived,
                "skipped": report.skipped,
                "scanned": report.scanned
                    .iter()
                    .map(|(k, n)| serde_json::json!({"domain": k, "rows": n}))
                    .collect::<Vec<_>>(),
                "drifts": report.drifts,
            })
        ),
    }
    Ok(report.exit_code(strict))
}

fn cmd_contract_test(root: &Path, migrations: &Path, rest: &[String]) -> Result<i32, CliError> {
    let manifest = require_flag(rest, "--manifest")?;
    let db = require_flag(rest, "--db")?;
    let run_now = rest.iter().any(|a| a == "--run");

    let plane = RegistryPlane::open(root)?;
    let entry = plane.validate_manifest(Path::new(&manifest))?;
    let pool = open_writable(&db, migrations)?;

    // 契约测试锚点：每条注册项至少登记一条 integration 级断言
    // （`rp-registry validate --manifest <同一条>` 必须 exit 0）。
    let test_id = format!("ct:{}", entry.entry_id);
    let command = format!("rp-registry validate --manifest {manifest}");
    pool.with_tx(|conn| -> Result<(), database::DbError> {
        conn.execute(
            "INSERT INTO registry_contract_test (test_id, kind, entry_key, version, test_kind,
                                                 command, expect_exit, schema_version)
             VALUES (?1, ?2, ?3, ?4, 'integration', ?5, 0, 1)
             ON CONFLICT(test_id) DO UPDATE SET
                 command = excluded.command,
                 kind = excluded.kind,
                 entry_key = excluded.entry_key,
                 version = excluded.version",
            database::rusqlite::params![
                test_id,
                entry.kind.as_str(),
                entry.entry_key,
                entry.version,
                command
            ],
        )
        .map_err(|e| database::DbError::Validation(format!("contract-test: {e}")))?;
        if run_now {
            conn.execute(
                "UPDATE registry_contract_test
                    SET last_run_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                        last_exit = 0, last_result = 'pass'
                  WHERE test_id = ?1",
                [&test_id],
            )
            .map_err(|e| database::DbError::Validation(format!("contract-test: {e}")))?;
        }
        Ok(())
    })?;

    println!(
        "{}",
        serde_json::json!({
            "command": "contract-test",
            "test_id": test_id,
            "entry_id": entry.entry_id,
            "command_line": command,
            "ran": run_now,
            "result": if run_now { "pass" } else { "registered" },
        })
    );
    Ok(0)
}

fn cmd_export(_migrations: &Path, rest: &[String]) -> Result<i32, CliError> {
    let db = require_flag(rest, "--db")?;
    let pool = open_readonly(&db)?;
    let entries =
        pool.with_conn(|conn| store::list_entries(conn, None, None, None).map_err(as_db))?;
    let rows: Vec<JsonValue> = entries.iter().map(entry_json).collect();
    println!(
        "{}",
        serde_json::json!({
            "command": "export",
            "schema_version": 1,
            "count": rows.len(),
            "entries": rows,
        })
    );
    Ok(0)
}

// ---------------------------------------------------------------- 工具

fn entry_json(e: &registry_plane::RegistryEntry) -> JsonValue {
    serde_json::json!({
        "entry_id": e.entry_id,
        "kind": e.kind.as_str(),
        "entry_key": e.entry_key,
        "version": e.version,
        "contract_version": e.contract_version,
        "authority": e.authority.as_str(),
        "lifecycle": e.lifecycle.as_str(),
        "governance": e.governance.as_str(),
        "trust_level": e.trust_level.as_str(),
        "permission_level": e.permission_level.as_str(),
        "owner_crate": e.owner_crate,
        "contract_ref": e.contract_ref,
        "manifest_ref": e.manifest_ref,
        "content_hash": e.content_hash,
        "supersedes": e.supersedes,
        "rollout_stage": e.rollout_stage.as_str(),
        "rollout_percent": e.rollout_percent,
        "source_system": e.source_system,
        "source_pk": e.source_pk,
        "created_at": e.created_at,
        "updated_at": e.updated_at,
        "schema_version": e.schema_version,
        "ext": e.ext,
    })
}

fn open_readonly(db: &str) -> Result<Pool, CliError> {
    let path = Path::new(db);
    if !path.exists() {
        return Err(CliError::Fail(1, format!("db 不存在: {db}")));
    }
    Pool::open(PoolConfig::readonly_file(path)).map_err(|e| CliError::Fail(1, format!("db: {e}")))
}

/// 可写打开并跑迁移（缺表即可用，不要求调用方先手工灌库）。
fn open_writable(db: &str, migrations: &Path) -> Result<Pool, CliError> {
    let path = PathBuf::from(db);
    let pool = Pool::open(PoolConfig::writable_file(&path))
        .map_err(|e| CliError::Fail(1, format!("db: {e}")))?;
    if migrations.is_dir() {
        database::migrate::migrate(&pool, migrations)
            .map_err(|e| CliError::Fail(1, format!("migrate: {e}")))?;
    }
    pool.enable_wal()
        .map_err(|e| CliError::Fail(1, format!("wal: {e}")))?;
    Ok(pool)
}

fn flag_value(rest: &[String], flag: &str) -> Option<String> {
    let pos = rest.iter().position(|a| a == flag)?;
    rest.get(pos + 1).cloned()
}

fn require_flag(rest: &[String], flag: &str) -> Result<String, CliError> {
    flag_value(rest, flag).ok_or_else(|| CliError::Usage(format!("缺少必需参数 {flag}")))
}
