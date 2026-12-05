//! a4：注册项变更（新增 / 升级 / 下线 / 灰度）产生可审计记录，且能按时间列出。
//!
//! 全部在**真实副本库**上跑：把生产 `migrations/platform.db` 复制到临时目录，
//! 跑 035/036 迁移，再用注册面的真实写路径造变更，最后用 `query_audit` 读回。
//! 生产库全程只读（只 `fs::copy`）。
//!
//! 对应验收：a4（可审计 + 按时间可列）。

use std::path::{Path, PathBuf};

use database::{DbPath, Pool, PoolConfig};
use registry_plane::model::RegistryError;
use registry_plane::store::{self, AuditQuery, RegistryPlane};
use registry_plane::RegistryEntry;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn prod_db() -> Option<PathBuf> {
    let candidates = [
        repo_root().join("migrations/platform.db"),
        PathBuf::from("/media/emo/code/pensting/research-platform/migrations/platform.db"),
    ];
    candidates.into_iter().find(|p| p.exists())
}

/// 复制生产库到临时目录并跑迁移；拿不到生产库就跳过（返回 None）。
fn fresh_db(tag: &str) -> Option<(PathBuf, Pool)> {
    let src = prod_db()?;
    let dir = std::env::temp_dir().join(format!("rp-a4-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let db = dir.join("probe.db");
    std::fs::copy(&src, &db).expect("copy prod db");
    let pool = Pool::open(PoolConfig::writable_file(&db)).expect("open");
    database::migrate::migrate(&pool, &repo_root().join("migrations")).expect("migrate");
    Some((db, pool))
}

fn sample_manifest() -> serde_json::Value {
    let path = repo_root().join("manifests/model-providers/openai.compatible.json");
    serde_json::from_slice(&std::fs::read(path).expect("read")).expect("json")
}

fn with_hash(mut v: serde_json::Value, version: &str) -> serde_json::Value {
    let obj = v.as_object_mut().expect("object");
    obj.insert("version".into(), serde_json::json!(version));
    obj.remove("content_hash");
    let h = RegistryEntry::recompute_content_hash(&v);
    v.as_object_mut()
        .expect("object")
        .insert("content_hash".into(), serde_json::json!(h));
    v
}

/// 四个动作各自留下一条 audit_event，且动作名可区分。
#[test]
fn four_actions_leave_distinguishable_audit_rows() {
    let Some((db, pool)) = fresh_db("actions") else {
        eprintln!("跳过：本机没有生产 platform.db");
        return;
    };
    let plane = RegistryPlane::open(&repo_root()).expect("open plane");

    let v1 = with_hash(sample_manifest(), "1.0.0");
    let e1 = plane.validate_manifest_value(&v1).expect("v1 契约");
    let v2 = with_hash(sample_manifest(), "1.0.1");
    let e2 = plane.validate_manifest_value(&v2).expect("v2 契约");

    // ① register ② upgrade ③ rollout ④ retire，各走真实写路径。
    let w1 = pool
        .with_tx(|c| {
            plane
                .register_with_audit(c, e1.clone(), "开发工程师", None)
                .map_err(as_db)
        })
        .expect("register");
    let w2 = pool
        .with_tx(|c| {
            plane
                .upgrade(c, e2.clone(), "开发工程师", None)
                .map_err(as_db)
        })
        .expect("upgrade");
    let w3 = pool
        .with_tx(|c| {
            plane
                .set_rollout(
                    c,
                    registry_plane::store::RolloutChange {
                        entry_id: &e2.entry_id,
                        stage: registry_plane::model::RolloutStage::Canary,
                        percent: 30,
                        reason: "灰度 30%",
                        actor: "架构师",
                        correlation_id: None,
                    },
                )
                .map_err(as_db)
        })
        .expect("rollout");
    let w4 = pool
        .with_tx(|c| {
            plane
                .retire(c, &e1.entry_id, "架构师", "被 1.0.1 取代", None)
                .map_err(as_db)
        })
        .expect("retire");

    assert_eq!(w1.action, "registry.register");
    assert_eq!(w2.action, "registry.upgrade");
    assert_eq!(w3.action, "registry.rollout");
    assert_eq!(w4.action, "registry.retire");
    // 四个 audit_event_id 必须互不相同（每条动作都有自己的记录）。
    let ids = [
        w1.audit_event_id,
        w2.audit_event_id,
        w3.audit_event_id,
        w4.audit_event_id,
    ];
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 4, "四个动作必须落在四条不同记录上: {ids:?}");

    // 应用层记录的 detail 必须带 kind / entry_key / source=app。
    let rows = pool
        .with_conn(|c| store::query_audit(c, &AuditQuery::recent()).map_err(as_db))
        .expect("query");
    let app_rows: Vec<_> = rows
        .iter()
        .filter(|r| {
            r.detail
                .as_deref()
                .map(|d| d.contains("\"source\":\"app\""))
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        app_rows.len(),
        4,
        "应有四条应用层记录，实得 {}",
        app_rows.len()
    );
    for r in &app_rows {
        let d = r.detail.as_deref().unwrap_or("");
        assert!(
            d.contains("\"kind\":\"model_provider\""),
            "detail 缺 kind: {d}"
        );
        assert!(d.contains("openai.compatible"), "detail 缺 entry_key: {d}");
        assert_eq!(
            r.entity_id.as_deref(),
            Some(w_for(&r.action, &w1, &w2, &w3, &w4))
        );
    }

    let _ = std::fs::remove_dir_all(db.parent().expect("parent"));
}

fn w_for<'a>(
    action: &str,
    w1: &'a store::RegistryWrite,
    w2: &'a store::RegistryWrite,
    w3: &'a store::RegistryWrite,
    w4: &'a store::RegistryWrite,
) -> &'a str {
    match action {
        "registry.register" => &w1.entry_id,
        "registry.upgrade" => &w2.entry_id,
        "registry.rollout" => &w3.entry_id,
        "registry.retire" => &w4.entry_id,
        _ => "",
    }
}

/// 触发器与迁移一起生效：直接写 registry_entry 也留痕（036 是「底线」）。
#[test]
fn triggers_record_even_without_application_layer() {
    let Some((db, pool)) = fresh_db("trigger") else {
        eprintln!("跳过：本机没有生产 platform.db");
        return;
    };
    pool.with_tx(|c| -> Result<(), database::DbError> {
        c.execute(
            "INSERT INTO registry_entry (
                entry_id, kind, entry_key, version, contract_version, authority, lifecycle,
                governance, trust_level, permission_level, owner_crate, contract_ref,
                content_hash, rollout_stage, rollout_percent, source_system,
                created_at, updated_at, schema_version)
             VALUES ('manual:e1','model_provider','e1','1.0.0','1.0.0','registry_entry','ENABLED',
                     'ACTIVE','official','T0','agent-engine','schemas/registry-entry/v1.json',
                     ?1,'off',0,'manual',
                     strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                     strftime('%Y-%m-%dT%H:%M:%fZ','now'),1)",
            [&"c".repeat(64)],
        )
        .map_err(|e| database::DbError::Validation(e.to_string()))?;
        c.execute(
            "UPDATE registry_entry SET version='1.0.1', updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE entry_id='manual:e1'",
            [],
        )
        .map_err(|e| database::DbError::Validation(e.to_string()))?;
        c.execute(
            "UPDATE registry_entry SET lifecycle='RETIRED', rollout_stage='retired', rollout_percent=0,
                     updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE entry_id='manual:e1'",
            [],
        )
        .map_err(|e| database::DbError::Validation(e.to_string()))?;
        Ok(())
    })
    .expect("手工写三动作");

    let rows = pool
        .with_conn(|c| store::query_audit(c, &AuditQuery::recent()).map_err(as_db))
        .expect("query");
    // query_audit 缺省过滤 source=app，这里要全部。
    let mut q = AuditQuery::recent();
    q.include_trigger = true;
    let all = pool
        .with_conn(|c| store::query_audit(c, &q).map_err(as_db))
        .expect("query all");
    let actions: Vec<&str> = all.iter().map(|r| r.action.as_str()).collect();
    for want in ["registry.register", "registry.upgrade", "registry.retire"] {
        assert!(
            actions.contains(&want),
            "触发器应产生 {want}，实得 {actions:?}"
        );
    }
    assert!(
        rows.is_empty(),
        "这些都是触发器记录，缺省过滤应把 app 视图留空"
    );

    // 每条都由触发器写，actor 带 trigger: 前缀。
    for r in &all {
        assert!(
            r.actor.starts_with("trigger:"),
            "手工写库产生的记录应来自触发器，实得 actor={}",
            r.actor
        );
    }

    let _ = std::fs::remove_dir_all(db.parent().expect("parent"));
}

/// 「按时间列出变更」：ts 单调不降，且时间戳精度一致（毫秒）。
///
/// 精度一致是本卡修过的一个真 bug：应用层原来用 `%SZ`（秒）而触发器用
/// `%fZ`（毫秒），同一秒内 `...15Z` 会排到 `...15.459Z` **之后**，
/// 按 ts 排序就会乱序。这里直接用字符串比较把该判据钉住。
#[test]
fn audit_rows_are_orderable_by_time() {
    let Some((db, pool)) = fresh_db("order") else {
        eprintln!("跳过：本机没有生产 platform.db");
        return;
    };
    let plane = RegistryPlane::open(&repo_root()).expect("open plane");
    let v1 = with_hash(sample_manifest(), "1.0.0");
    let v2 = with_hash(sample_manifest(), "1.0.1");
    let e1 = plane.validate_manifest_value(&v1).expect("v1");
    let e2 = plane.validate_manifest_value(&v2).expect("v2");

    pool.with_tx(|c| {
        plane
            .register_with_audit(c, e1.clone(), "开发工程师", None)
            .map_err(as_db)
    })
    .expect("register");
    pool.with_tx(|c| {
        plane
            .upgrade(c, e2.clone(), "开发工程师", None)
            .map_err(as_db)
    })
    .expect("upgrade");
    pool.with_tx(|c| {
        plane
            .retire(c, &e1.entry_id, "架构师", "下线", None)
            .map_err(as_db)
    })
    .expect("retire");

    let mut q = AuditQuery::recent();
    q.include_trigger = true;
    let rows = pool
        .with_conn(|c| store::query_audit(c, &q).map_err(as_db))
        .expect("query");
    assert!(rows.len() >= 3, "至少三条记录，实得 {}", rows.len());

    let ts: Vec<&str> = rows.iter().map(|r| r.ts.as_str()).collect();
    let mut sorted = ts.clone();
    sorted.sort_unstable();
    assert_eq!(ts, sorted, "记录必须按 ts 升序排列: {ts:?}");

    // 精度一致：全部是 `YYYY-MM-DDTHH:MM:SS.mmmZ`（24 字符）。
    for t in &ts {
        assert_eq!(t.len(), 24, "时间戳必须是毫秒精度，实得 `{t}`");
        assert!(t.ends_with('Z'), "时间戳必须以 Z 结尾: {t}");
    }

    // audit_event 上必须存在含 ts 的索引（按时间列查询的基本前提）。
    let has_ts_index = pool
        .with_conn(|c| {
            let mut stmt = c
                .prepare("SELECT name FROM pragma_index_list('audit_event')")
                .map_err(|e| database::DbError::Validation(e.to_string()))?;
            let names: Vec<String> = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| database::DbError::Validation(e.to_string()))?
                .filter_map(Result::ok)
                .collect();
            Ok::<_, database::DbError>(names)
        })
        .expect("index list");
    let mut found = false;
    for name in has_ts_index {
        let cols = pool
            .with_conn(|c| {
                let mut stmt = c
                    .prepare("SELECT name FROM pragma_index_info(?1)")
                    .map_err(|e| database::DbError::Validation(e.to_string()))?;
                let names: Vec<String> = stmt
                    .query_map([&name], |r| r.get::<_, String>(0))
                    .map_err(|e| database::DbError::Validation(e.to_string()))?
                    .filter_map(Result::ok)
                    .collect();
                Ok::<_, database::DbError>(names)
            })
            .expect("index info");
        if cols.iter().any(|c| c == "ts") {
            found = true;
        }
    }
    assert!(found, "audit_event 需要有覆盖 ts 列的索引");

    let _ = std::fs::remove_dir_all(db.parent().expect("parent"));
}

/// 版本比较在事务内做：重复版本与降级都必须被拒（修 TOCTOU 后的行为）。
#[test]
fn duplicate_and_downgrade_are_rejected_in_tx() {
    let Some((db, pool)) = fresh_db("version") else {
        eprintln!("跳过：本机没有生产 platform.db");
        return;
    };
    let plane = RegistryPlane::open(&repo_root()).expect("open plane");
    let v1 = with_hash(sample_manifest(), "1.0.0");
    let e1 = plane.validate_manifest_value(&v1).expect("v1");
    pool.with_tx(|c| {
        plane
            .register_with_audit(c, e1.clone(), "dev", None)
            .map_err(as_db)
    })
    .expect("首次注册");

    // 同版本再注册 → 主键冲突。
    let dup = pool
        .with_tx(|c| {
            plane
                .register_with_audit(c, e1.clone(), "dev", None)
                .map_err(as_db)
        })
        .expect_err("重复注册必须被拒");
    let dup_msg = dup.to_string();
    assert!(
        dup_msg.contains("UNIQUE") || dup_msg.contains("version"),
        "重复注册的错误应指向版本冲突，实得: {dup_msg}"
    );

    // 降级 → 版本错误。
    let v0 = with_hash(sample_manifest(), "0.9.0");
    let e0 = plane.validate_manifest_value(&v0).expect("v0");
    let dg = pool
        .with_tx(|c| plane.upgrade(c, e0.clone(), "dev", None).map_err(as_db))
        .expect_err("降级必须被拒");
    assert!(
        dg.to_string().contains("not greater than existing version"),
        "降级错误应说明 version 未递增，实得: {dg}"
    );

    let _ = std::fs::remove_dir_all(db.parent().expect("parent"));
}

fn as_db(e: RegistryError) -> database::DbError {
    database::DbError::Validation(e.to_string())
}

#[allow(dead_code)]
fn _path_marker(p: &Path) -> DbPath {
    DbPath::File(p.to_path_buf())
}
