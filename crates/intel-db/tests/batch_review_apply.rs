//! M10 批次审核台账 vulnerability 域权威通道：decide → apply 翻转
//! knowledge_entity_source_assessments 身份源（V0012，cisa-kev / pocindex）
//! 并追加评估日志 → undo 回退到 apply 前状态。未导入实体条目按失败计
//! （诚实面）；weapon/poc/poc_sensitive 未接线保持 ledger_only。
//!
//! RP_TEST_PG_DSN 门控（publication_replay 同口径）：CI 无 PG service 提前
//! 返回；RP_REQUIRE_PG_TESTS=1 时缺失/不可用即 panic（本地隔离 PG 实跑）。

use intel_db::batch_review::{self, Selector};
use intel_db::{open_pool, run_migrations, PgConfig};

fn pool() -> Option<intel_db::PgPool> {
    let dsn = match std::env::var("RP_TEST_PG_DSN") {
        Ok(value) => value,
        Err(_) if std::env::var_os("RP_REQUIRE_PG_TESTS").is_some() => {
            panic!("RP_TEST_PG_DSN is required when RP_REQUIRE_PG_TESTS=1")
        }
        Err(_) => {
            eprintln!("SKIP: RP_TEST_PG_DSN not configured (local-only PG integration)");
            return None;
        }
    };
    let pool = open_pool(&PgConfig {
        dsn,
        max_connections: 4,
    });
    let pool = match pool {
        Ok(pool) => pool,
        Err(error) if std::env::var_os("RP_REQUIRE_PG_TESTS").is_some() => {
            panic!("PostgreSQL test pool unavailable with RP_REQUIRE_PG_TESTS=1: {error}")
        }
        Err(_) => return None,
    };
    let mut conn = match pool.get() {
        Ok(conn) => conn,
        Err(error) if std::env::var_os("RP_REQUIRE_PG_TESTS").is_some() => {
            panic!("PostgreSQL test connection unavailable with RP_REQUIRE_PG_TESTS=1: {error}")
        }
        Err(_) => return None,
    };
    if let Err(error) = run_migrations(&mut conn) {
        if std::env::var_os("RP_REQUIRE_PG_TESTS").is_some() {
            panic!("PostgreSQL migration failed with RP_REQUIRE_PG_TESTS=1: {error}");
        }
        return None;
    }
    Some(pool)
}

fn suffix() -> String {
    format!(
        "{}{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

/// 夹具：一个已导入的 vulnerability 实体（两个身份源）+ 一个批次
/// （A=已导入实体 APPROVED / C=未导入实体，失败面）。DEFERRED 语义与
/// 未接线域语义走 [`deferred_and_unwired_domains_stay_honest`] 独立夹具。
/// 日志表 append-only（触发器禁 UPDATE/DELETE），夹具按 suffix 唯一不清理。
fn fixture(pool: &intel_db::PgPool, sfx: &str) -> (String, Vec<String>) {
    let mut conn = pool.get().unwrap();
    let entity_ref_id = format!("ker-test-{sfx}");
    let cve_a = format!("CVE-TEST-{sfx}-A");
    let cve_c = format!("CVE-NOENT-{sfx}");
    let src_a = format!("kesrc-test-{sfx}-a");
    let src_b = format!("kesrc-test-{sfx}-b");
    conn.execute(
        "INSERT INTO knowledge_entity_refs (entity_ref_id, entity_type, canonical_key)
         VALUES ($1, 'vulnerability', $2)",
        &[&entity_ref_id, &cve_a],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO knowledge_entity_sources
             (source_ref_id, entity_ref_id, source_system, source_entity_id, source_version)
         VALUES ($1, $2, 'knowledge.cisa-kev', $3, '0.1.0@test'),
                ($4, $2, 'knowledge.pocindex-kev', $3, '0.1.0@test')",
        &[&src_a, &entity_ref_id, &cve_a, &src_b],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO knowledge_entity_source_assessments (source_ref_id) VALUES ($1), ($2)",
        &[&src_a, &src_b],
    )
    .unwrap();

    let batch_id = format!("batch-test-apply-vuln-{sfx}");
    conn.execute(
        "INSERT INTO review_batch (batch_id, domain, source_file, source_sha256)
         VALUES ($1, 'vulnerability', 'test-fixture.json', $2)",
        &[&batch_id, &format!("{:0>64}", "0")],
    )
    .unwrap();
    for cve in [&cve_a, &cve_c] {
        conn.execute(
            "INSERT INTO review_batch_item (batch_id, candidate_id, priority_rank)
             VALUES ($1, $2, 0)",
            &[&batch_id, cve],
        )
        .unwrap();
    }
    (batch_id, vec![cve_a, cve_c])
}

#[test]
fn vulnerability_apply_and_undo_round_trip() {
    let Some(pool) = pool() else { return };
    let sfx = suffix();
    let (batch_id, candidates) = fixture(&pool, &sfx);
    let cve_a = candidates[0].clone();
    let cve_c = candidates[1].clone();

    // decide：A=APPROVED（含 C 一并决策，C 无实体行走失败面）。
    batch_review::decide(
        &pool,
        &batch_id,
        &Selector::AllPending,
        "APPROVED",
        "tester",
        "test round trip",
        true,
    )
    .unwrap();

    // apply dry-run：路由面标注 entity_source_assessments。
    let dry = batch_review::apply_batch(&pool, &batch_id, None, false).unwrap();
    assert_eq!(dry["mode"], "dry_run", "dry-run default: {dry}");
    assert_eq!(dry["routed"], "entity_source_assessments", "routed: {dry}");

    // apply 实跑：A 成功（2 条评估写入），C 未导入实体按失败计。
    let applied = batch_review::apply_batch(&pool, &batch_id, None, true).unwrap();
    assert_eq!(
        applied["mode"], "entity_source_assessments",
        "applied: {applied}"
    );
    assert_eq!(applied["succeeded"], 1, "applied: {applied}");
    assert_eq!(applied["assessment_writes"], 2, "applied: {applied}");
    assert_eq!(applied["failed"], 1, "applied: {applied}");
    assert_eq!(
        applied["failures"][0]["error"],
        "vulnerability entity ref not imported (canonical_key miss)",
        "failure shape: {applied}"
    );
    assert_eq!(
        applied["failures"][0]["candidate_id"], cve_c,
        "failure names the unimported entity: {applied}"
    );

    // 权威侧断言：A 的两个身份源已 APPROVED 且各有一条评估日志。
    let mut conn = pool.get().unwrap();
    let n: i64 = conn
        .query_one(
            "SELECT count(*) AS n FROM knowledge_entity_source_assessments a
             JOIN knowledge_entity_sources s USING (source_ref_id)
             WHERE s.source_entity_id=$1 AND a.review_status='APPROVED'",
            &[&cve_a],
        )
        .unwrap()
        .get("n");
    assert_eq!(n, 2, "both identity sources approved");
    let logs: i64 = conn
        .query_one(
            "SELECT count(*) AS n FROM knowledge_entity_source_review_log l
             JOIN knowledge_entity_sources s USING (source_ref_id)
             WHERE s.source_entity_id=$1 AND l.to_status='APPROVED'
               AND l.reason LIKE 'batch-review %'",
            &[&cve_a],
        )
        .unwrap()
        .get("n");
    assert_eq!(logs, 2, "append-only assessment log rows written");
    drop(conn);

    // undo：A 的评估回退到 UNREVIEWED（最近一条日志的 from_status），
    // 台账决策回 PENDING、applied_at 清空。
    let undone = batch_review::undo(&pool, &batch_id, &candidates, "tester", true).unwrap();
    assert_eq!(undone["authoritative_reverted"], 1, "undone: {undone}");
    let mut conn = pool.get().unwrap();
    let n: i64 = conn
        .query_one(
            "SELECT count(*) AS n FROM knowledge_entity_source_assessments a
             JOIN knowledge_entity_sources s USING (source_ref_id)
             WHERE s.source_entity_id=$1 AND a.review_status='APPROVED'",
            &[&cve_a],
        )
        .unwrap()
        .get("n");
    assert_eq!(n, 0, "assessments reverted to UNREVIEWED");
    let undo_logs: i64 = conn
        .query_one(
            "SELECT count(*) AS n FROM knowledge_entity_source_review_log l
             JOIN knowledge_entity_sources s USING (source_ref_id)
             WHERE s.source_entity_id=$1 AND l.reason='batch review undo'",
            &[&cve_a],
        )
        .unwrap()
        .get("n");
    assert_eq!(undo_logs, 2, "undo leaves its own log rows");
    let pending: i64 = conn
        .query_one(
            "SELECT count(*) AS n FROM review_batch_item
             WHERE batch_id=$1 AND decision='PENDING' AND applied_at IS NULL",
            &[&batch_id],
        )
        .unwrap()
        .get("n");
    assert_eq!(
        pending, 2,
        "ledger decisions reverted (C was never applied)"
    );
}

#[test]
fn deferred_records_review_without_authoritative_change() {
    let Some(pool) = pool() else { return };
    let sfx = suffix();
    let mut conn = pool.get().unwrap();

    // DEFERRED 批次：审核已发生、权威侧不动，仍标 applied（不留尾差）。
    let entity_ref_id = format!("ker-test-{sfx}");
    let cve_d = format!("CVE-TEST-{sfx}-D");
    let src = format!("kesrc-test-{sfx}-d");
    conn.execute(
        "INSERT INTO knowledge_entity_refs (entity_ref_id, entity_type, canonical_key)
         VALUES ($1, 'vulnerability', $2)",
        &[&entity_ref_id, &cve_d],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO knowledge_entity_sources
             (source_ref_id, entity_ref_id, source_system, source_entity_id, source_version)
         VALUES ($1, $2, 'knowledge.cisa-kev', $3, '0.1.0@test')",
        &[&src, &entity_ref_id, &cve_d],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO knowledge_entity_source_assessments (source_ref_id) VALUES ($1)",
        &[&src],
    )
    .unwrap();
    let batch_d = format!("batch-test-defer-vuln-{sfx}");
    conn.execute(
        "INSERT INTO review_batch (batch_id, domain, source_file, source_sha256)
         VALUES ($1, 'vulnerability', 'test-fixture.json', $2)",
        &[&batch_d, &format!("{:0>64}", "0")],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO review_batch_item (batch_id, candidate_id, priority_rank)
         VALUES ($1, $2, 0)",
        &[&batch_d, &cve_d],
    )
    .unwrap();
    drop(conn);
    batch_review::decide(
        &pool,
        &batch_d,
        &Selector::AllPending,
        "DEFERRED",
        "tester",
        "not enough evidence",
        true,
    )
    .unwrap();
    let applied = batch_review::apply_batch(&pool, &batch_d, None, true).unwrap();
    assert_eq!(applied["succeeded"], 1, "deferred applied: {applied}");
    assert_eq!(applied["assessment_writes"], 0, "deferred: {applied}");
    let mut conn = pool.get().unwrap();
    let status: String = conn
        .query_one(
            "SELECT a.review_status AS s FROM knowledge_entity_source_assessments a
             WHERE a.source_ref_id=$1",
            &[&src],
        )
        .unwrap()
        .get("s");
    assert_eq!(status, "UNREVIEWED", "deferred leaves assessment untouched");
    drop(conn);
}

/// poc 域权威路由（RTIS curation overlay）：APPROVED → entries[]（curated
/// lane），REJECTED → excluded_knowledge_ids[]（candidate lane 排除），
/// 缺行按失败计；undo 按 provenance 回退且不动既有 curation 条目。
#[test]
fn poc_apply_routes_to_rtis_overlay_and_undo() {
    let Some(pool) = pool() else { return };
    let sfx = suffix();
    let tmp = std::env::temp_dir().join(format!("batch-review-poc-{sfx}"));
    std::fs::create_dir_all(&tmp).unwrap();
    let corpus_path = tmp.join("knowledge.db");
    let overlay_path = tmp.join("k_meta_overlay.json");

    // RTIS 语料夹具：最小 poc 表（权威写只读 code/kind/category/tags）。
    let conn = database::rusqlite::Connection::open(&corpus_path).unwrap();
    conn.execute_batch(
        "CREATE TABLE poc (id INTEGER PRIMARY KEY, code TEXT NOT NULL, title TEXT NOT NULL,
         kind TEXT, category TEXT, cve TEXT, component TEXT, versions TEXT, severity TEXT,
         language TEXT, source TEXT, source_url TEXT, tags TEXT, verified INTEGER, updated_at TEXT);
         INSERT INTO poc (id, code, title, kind, category, tags) VALUES
           (101, 'code-alpha', 'poc 101', 'poc', 'info-leak', 'nacos, actuator'),
           (102, 'code-beta', 'poc 102', 'script', 'auth-bypass', NULL);",
    )
    .unwrap();
    drop(conn);
    std::fs::write(
        &overlay_path,
        serde_json::to_string_pretty(&serde_json::json!({
            "schema_version": 1,
            "entries": [
                {"knowledge_id": 900001, "code": "pre-existing-curation-entry"}
            ],
            "relations": [],
            "external_entities": [],
        }))
        .unwrap(),
    )
    .unwrap();

    // env 指向夹具（测试内自清，线程=1 纪律下无跨测试漂移）。
    std::env::set_var("RP_RTIS_DB", &corpus_path);
    std::env::set_var("RP_SEARCH_CURATION_OVERLAY", &overlay_path);

    let batch_id = format!("batch-test-poc-overlay-{sfx}");
    let mut conn = pool.get().unwrap();
    conn.execute(
        "INSERT INTO review_batch (batch_id, domain, source_file, source_sha256)
         VALUES ($1, 'poc', 'test-fixture.json', $2)",
        &[&batch_id, &format!("{:0>64}", "0")],
    )
    .unwrap();
    for cid in ["rtis-poc-101", "rtis:poc:102", "rtis-poc-404"] {
        conn.execute(
            "INSERT INTO review_batch_item (batch_id, candidate_id, priority_rank)
             VALUES ($1, $2, 0)",
            &[&batch_id, &cid],
        )
        .unwrap();
    }
    drop(conn);
    batch_review::decide(
        &pool,
        &batch_id,
        &Selector::Ids(vec!["rtis-poc-101".into()]),
        "APPROVED",
        "tester",
        "curate poc 101",
        true,
    )
    .unwrap();
    batch_review::decide(
        &pool,
        &batch_id,
        &Selector::Ids(vec!["rtis:poc:102".into()]),
        "REJECTED",
        "tester",
        "reject poc 102",
        true,
    )
    .unwrap();
    batch_review::decide(
        &pool,
        &batch_id,
        &Selector::Ids(vec!["rtis-poc-404".into()]),
        "APPROVED",
        "tester",
        "missing row case",
        true,
    )
    .unwrap();

    let dry = batch_review::apply_batch(&pool, &batch_id, None, false).unwrap();
    assert_eq!(dry["routed"], "rtis_overlay", "poc dry-run routed: {dry}");

    let applied = batch_review::apply_batch(&pool, &batch_id, None, true).unwrap();
    assert_eq!(applied["mode"], "rtis_overlay", "applied: {applied}");
    assert_eq!(applied["succeeded"], 2, "applied: {applied}");
    assert_eq!(applied["overlay_writes"], 2, "applied: {applied}");
    assert_eq!(applied["failed"], 1, "applied: {applied}");
    assert_eq!(
        applied["failures"][0]["error"], "rtis poc row 404 not found in corpus db",
        "failure shape: {applied}"
    );

    // 权威面断言：101 进 curated、102 进排除、既有 curation 条目不动。
    let overlay: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&overlay_path).unwrap()).unwrap();
    let entries = overlay["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "pre-existing entry kept: {overlay}");
    let curated_101 = entries
        .iter()
        .find(|e| e["knowledge_id"].as_i64() == Some(101))
        .expect("poc 101 curated");
    assert_eq!(curated_101["code"], "code-alpha", "code from corpus row");
    assert_eq!(
        curated_101["rip_curation_provenance"]["batch_id"], batch_id,
        "provenance recorded"
    );
    let excluded = overlay["excluded_knowledge_ids"].as_array().unwrap();
    assert_eq!(excluded, &[serde_json::json!(102)], "poc 102 excluded");

    // undo：本批 provenance 条目移除、排除撤销，既有 curation 条目不动。
    let undone = batch_review::undo(
        &pool,
        &batch_id,
        &["rtis-poc-101".to_string(), "rtis:poc:102".to_string()],
        "tester",
        true,
    )
    .unwrap();
    assert_eq!(undone["authoritative_reverted"], 2, "undone: {undone}");
    let overlay: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&overlay_path).unwrap()).unwrap();
    assert_eq!(
        overlay["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["knowledge_id"].as_i64())
            .collect::<Vec<_>>(),
        [Some(900001)],
        "only pre-existing entry remains: {overlay}"
    );
    assert_eq!(
        overlay["excluded_knowledge_ids"].as_array().unwrap(),
        &Vec::<serde_json::Value>::new(),
        "exclusion reverted"
    );

    std::env::remove_var("RP_RTIS_DB");
    std::env::remove_var("RP_SEARCH_CURATION_OVERLAY");
    let _ = std::fs::remove_dir_all(&tmp);
}
