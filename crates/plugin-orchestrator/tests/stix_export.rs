//! 已批准图谱 → STIX 2.1 Bundle 的导出面。
//!
//! 这个文件锁的是「导出必须由人审驱动的状态决定」：投影写进去的一切都是
//! CANDIDATE，只有 `review_status='APPROVED'` 的关系才进 Bundle。因此测试
//! 必须自己造出那条批准（源 → 关系两阶段），不能靠 seed 数据假装已批准。

use std::time::Duration;

use database::{migrate, DbPath, Pool, PoolConfig};
use serde_json::{json, Value};

fn repo_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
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
        && std::process::Command::new(python)
            .args(["-I", "-c", "import stix2"])
            .status()
            .is_ok_and(|status| status.success())
}

/// 在隔离 PG 里造一条完整链路：实体 + 源 + 关系 + 证据，然后按两阶段批准。
///
/// 不用 `project_stix_relationship_candidates` 造数据，因为那条路径要求
/// ATT&CK 全量 Bundle（29 秒）；这里要测的是导出，不是投影。
fn seed_approved_edge(pg_pool: &intel_db::PgPool) -> (String, String) {
    let mut conn = pg_pool.get().unwrap();
    let mut tx = conn.transaction().unwrap();
    // 两个实体：一个 detection_strategy，一个 attack_pattern。
    for (entity_ref_id, entity_type, canonical_key) in [
        ("ker-export-ds", "detection_strategy", "DET0001"),
        ("ker-export-ap", "attack_pattern", "T1000"),
    ] {
        tx.execute(
            "INSERT INTO knowledge_entity_refs (entity_ref_id, entity_type, canonical_key)
             VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
            &[&entity_ref_id, &entity_type, &canonical_key],
        )
        .unwrap();
    }
    // 源身份用真实 STIX id，导出才有 id 可逆推。
    for (source_ref_id, entity_ref_id, source_entity_id) in [
        (
            "kesrc-export-ds",
            "ker-export-ds",
            "x-mitre-detection-strategy--11111111-1111-4111-8111-111111111111",
        ),
        (
            "kesrc-export-ap",
            "ker-export-ap",
            "attack-pattern--22222222-2222-4222-8222-222222222222",
        ),
    ] {
        tx.execute(
            "INSERT INTO knowledge_entity_sources (
                 source_ref_id, entity_ref_id, source_system, source_entity_id,
                 source_version, canonical_uri, source_commit, content_sha256, source_state
             ) VALUES ($1,$2,'knowledge.attack-stix',$3,'0.1.2',$4,$5,$6,'CURRENT')
             ON CONFLICT DO NOTHING",
            &[
                &source_ref_id,
                &entity_ref_id,
                &source_entity_id,
                &format!("https://attack.mitre.org#{source_entity_id}"),
                &"f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7",
                &"a".repeat(64),
            ],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO knowledge_entity_source_assessments (source_ref_id)
             VALUES ($1) ON CONFLICT DO NOTHING",
            &[&source_ref_id],
        )
        .unwrap();
    }
    // 证据实体 + 源（关系批准要求至少一条 CURRENT、带 uri 与 hash 的 evidence 源）。
    tx.execute(
        "INSERT INTO knowledge_entity_refs (entity_ref_id, entity_type, canonical_key)
         VALUES ('ker-export-ev','evidence','relationship--33333333-3333-4333-8333-333333333333')
         ON CONFLICT DO NOTHING",
        &[],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO knowledge_entity_sources (
             source_ref_id, entity_ref_id, source_system, source_entity_id,
             source_version, canonical_uri, source_commit, content_sha256, source_state
         ) VALUES ('kesrc-export-ev','ker-export-ev','knowledge.attack-stix',
                   'relationship--33333333-3333-4333-8333-333333333333','0.1.2',
                   'https://attack.mitre.org#relationship--33333333-3333-4333-8333-333333333333',
                   'f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7',$1,'CURRENT')
         ON CONFLICT DO NOTHING",
        &[&"b".repeat(64)],
    )
    .unwrap();
    // 评估行必须存在：`review_entity_source` 通过 JOIN assessments 定位源，
    // 少了这一行批准会报 "source reference not found"，看起来像源不存在。
    tx.execute(
        "INSERT INTO knowledge_entity_source_assessments (source_ref_id)
         VALUES ('kesrc-export-ev') ON CONFLICT DO NOTHING",
        &[],
    )
    .unwrap();

    // 关系：DETECTS，方向与 STIX `detects` 一致（不反转）。
    tx.execute(
        "INSERT INTO knowledge_relations (
             relation_id, src_id, dst_id, relation_type, relation_evidence,
             relation_source, confidence, review_status
         ) VALUES ('krel-export-1','ker-export-ds','ker-export-ap','DETECTS',$1,
                   'stix2.1:knowledge.attack-stix:0.1.2',0.5,'CANDIDATE')
         ON CONFLICT DO NOTHING",
        &[&json!({
            "stix_relationship_id":
                "relationship--33333333-3333-4333-8333-333333333333",
            "bundle_sha256": "c".repeat(64),
            "license_identifier": "MITRE-ATTACK-License",
            "projection": "rip.stix2.1.metadata_only",
        })],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO knowledge_relation_evidence (
             relation_id, evidence_entity_ref_id, evidence_source_ref_id, evidence_role
         ) VALUES ('krel-export-1','ker-export-ev','kesrc-export-ev','supports')
         ON CONFLICT DO NOTHING",
        &[],
    )
    .unwrap();
    tx.commit().unwrap();
    drop(conn);

    // 两阶段批准：先源，后关系。
    intel_db::knowledge_graph::review_entity_source(
        pg_pool,
        "kesrc-export-ev",
        domain::kcard::EntitySourceReviewStatus::Approved,
        &intel_db::knowledge_graph::EntitySourceAssessmentInput {
            trust_class: domain::kcard::SourceTrustClass::OfficialPrimary,
            license_expression: "MITRE-ATTACK-License".to_string(),
            license_status: domain::kcard::SourceLicenseStatus::Verified,
        },
        "export fixture",
        "test-reviewer",
    )
    .unwrap();
    intel_db::knowledge_graph::decide_relation(
        pg_pool,
        &domain::kcard::KnowledgeRelationId::try_new("krel-export-1").unwrap(),
        domain::kcard::RelationReviewStatus::Approved,
        "export fixture",
        "test-reviewer",
    )
    .unwrap();

    (
        "x-mitre-detection-strategy--11111111-1111-4111-8111-111111111111".to_string(),
        "attack-pattern--22222222-2222-4222-8222-222222222222".to_string(),
    )
}

#[test]
fn export_names_the_absence_of_approvals_instead_of_emitting_an_empty_bundle() {
    let Ok(dsn) = std::env::var("RP_TEST_PG_DSN") else {
        eprintln!("SKIP: RP_TEST_PG_DSN is not set; never export from a default database");
        return;
    };
    let pg_pool = intel_db::open_pool(&intel_db::PgConfig {
        dsn,
        max_connections: 2,
    })
    .unwrap();
    intel_db::run_migrations(&mut pg_pool.get().unwrap()).unwrap();

    let (objects, report) = intel_db::knowledge_graph::export_approved_stix_objects(
        &pg_pool,
        Some("knowledge.no-such-source"),
        100,
    )
    .unwrap();
    assert!(objects.is_empty());
    assert_eq!(report.entities, 0);
    assert_eq!(report.relationships, 0);
}

#[test]
fn export_rejects_an_unbounded_limit() {
    let Ok(dsn) = std::env::var("RP_TEST_PG_DSN") else {
        eprintln!("SKIP: RP_TEST_PG_DSN is not set");
        return;
    };
    let pg_pool = intel_db::open_pool(&intel_db::PgConfig {
        dsn,
        max_connections: 1,
    })
    .unwrap();
    intel_db::run_migrations(&mut pg_pool.get().unwrap()).unwrap();
    assert!(intel_db::knowledge_graph::export_approved_stix_objects(&pg_pool, None, 0).is_err());
    assert!(
        intel_db::knowledge_graph::export_approved_stix_objects(&pg_pool, None, 50_001).is_err()
    );
}

#[test]
fn approved_graph_round_trips_through_a_real_stix_2_1_bundle() {
    if !worker_ready() {
        eprintln!("SKIP: project Python venv does not have the locked stix2 dependency");
        return;
    }
    let Ok(dsn) = std::env::var("RP_TEST_PG_DSN") else {
        eprintln!("SKIP: RP_TEST_PG_DSN is not set");
        return;
    };
    let pg_pool = intel_db::open_pool(&intel_db::PgConfig {
        dsn,
        max_connections: 2,
    })
    .unwrap();
    intel_db::run_migrations(&mut pg_pool.get().unwrap()).unwrap();
    let (ds_id, ap_id) = seed_approved_edge(&pg_pool);

    let (objects, report) = intel_db::knowledge_graph::export_approved_stix_objects(
        &pg_pool,
        Some("knowledge.attack-stix"),
        100,
    )
    .unwrap();
    assert_eq!(report.relationships, 1, "one approved edge expected");
    assert_eq!(report.relationships_without_stix_type, 0);
    assert_eq!(report.relationships_with_detached_endpoints, 0);
    assert_eq!(report.entities_without_stix_identity, 0);
    // 两个端点 + 一条关系。
    assert_eq!(objects.len(), 3);

    // 装配结果必须能被真正的 STIX 2.1 校验器接受——这是导出面与格式合规
    // 的分界线：本函数只保证语义，ToolRun 才保证它合法。
    let registry_pool = pool();
    plugin_orchestrator::register_stix_interop_tool(&registry_pool).unwrap();
    let exported = plugin_orchestrator::run_stix_interop_tool(
        &registry_pool,
        &json!({"op": "export", "objects": objects}),
    )
    .unwrap();
    assert_eq!(exported["operation"], "export");
    assert_eq!(exported["write_performed"], false);
    let bundle: Value = serde_json::from_str(exported["bundle_json"].as_str().unwrap()).unwrap();
    assert_eq!(bundle["type"], "bundle");
    let exported_objects = bundle["objects"].as_array().unwrap();
    assert_eq!(exported_objects.len(), 3);
    let relationship = exported_objects
        .iter()
        .find(|object| object["type"] == "relationship")
        .expect("relationship must survive the round trip");
    assert_eq!(relationship["relationship_type"], "detects");
    // 方向必须与投影前的 STIX 一致：detection_strategy 检测 attack_pattern。
    assert_eq!(relationship["source_ref"], ds_id);
    assert_eq!(relationship["target_ref"], ap_id);
    // 原始 relationship id 必须原样恢复，不是重新生成的。
    assert_eq!(
        relationship["id"],
        "relationship--33333333-3333-4333-8333-333333333333"
    );
}

#[test]
fn candidate_edges_are_not_exported_even_when_their_endpoints_exist() {
    let Ok(dsn) = std::env::var("RP_TEST_PG_DSN") else {
        eprintln!("SKIP: RP_TEST_PG_DSN is not set");
        return;
    };
    let pg_pool = intel_db::open_pool(&intel_db::PgConfig {
        dsn,
        max_connections: 2,
    })
    .unwrap();
    intel_db::run_migrations(&mut pg_pool.get().unwrap()).unwrap();
    let mut conn = pg_pool.get().unwrap();

    // 一条从未被批准的边，端点齐备。
    for (entity_ref_id, entity_type, canonical_key, source_entity_id) in [
        (
            "ker-cand-ds",
            "detection_strategy",
            "DET9999",
            "x-mitre-detection-strategy--44444444-4444-4444-8444-444444444444",
        ),
        (
            "ker-cand-ap",
            "attack_pattern",
            "T9999",
            "attack-pattern--55555555-5555-4555-8555-555555555555",
        ),
    ] {
        conn.execute(
            "INSERT INTO knowledge_entity_refs (entity_ref_id, entity_type, canonical_key)
             VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
            &[&entity_ref_id, &entity_type, &canonical_key],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO knowledge_entity_sources (
                 source_ref_id, entity_ref_id, source_system, source_entity_id,
                 source_version, canonical_uri, source_commit, content_sha256, source_state
             ) VALUES ($1,$2,'knowledge.candidate-only',$3,'0.1.2',$4,$5,$6,'CURRENT')
             ON CONFLICT DO NOTHING",
            &[
                &format!("kesrc-{entity_ref_id}"),
                &entity_ref_id,
                &source_entity_id,
                &format!("https://example.invalid#{source_entity_id}"),
                &"d".repeat(64),
                &"e".repeat(64),
            ],
        )
        .unwrap();
    }
    conn.execute(
        "INSERT INTO knowledge_relations (
             relation_id, src_id, dst_id, relation_type, relation_evidence,
             relation_source, confidence, review_status
         ) VALUES ('krel-cand-1','ker-cand-ds','ker-cand-ap','DETECTS','{}',
                   'stix2.1:knowledge.candidate-only:0.1.2',0.5,'CANDIDATE')
         ON CONFLICT DO NOTHING",
        &[],
    )
    .unwrap();
    drop(conn);

    let (objects, report) = intel_db::knowledge_graph::export_approved_stix_objects(
        &pg_pool,
        Some("knowledge.candidate-only"),
        100,
    )
    .unwrap();
    assert!(
        objects.is_empty(),
        "a CANDIDATE edge must never be exported"
    );
    assert_eq!(report.relationships, 0);
}
