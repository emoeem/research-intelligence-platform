//! rp-graph-review — operator CLI for reviewing the projected knowledge graph.
//!
//! `rp-graph` seeds the PostgreSQL identity graph with candidate relations from
//! a pinned STIX source. Nothing it writes is approved, and the review path had
//! no operator entry point at all: `intel_db::knowledge_graph` exposes
//! `review_entity_source` and `decide_relation` but only integration tests ever
//! called them, so the 21,663 ATT&CK candidates could never become approved
//! knowledge through a governed route.
//!
//! This binary is that route. It keeps the two-stage contract intact:
//!
//! 1. `sources` / `approve-source` — a source snapshot must carry an APPROVED
//!    provenance assessment with an assessed trust class and a reviewed license
//!    before any relation backed by it can be approved.
//! 2. `relations` / `approve-relation` / `reject-relation` — relations are only
//!    then decided, and approval still requires at least one current, hashed,
//!    URI-backed Evidence source whose assessment is APPROVED.
//!
//! Both stages require a reviewer identity and a non-empty reason; the auditor
//! trail is the PostgreSQL review-log tables, not a log line.
//!
//! Usage:
//!
//! ~~~bash
//! rp-graph-review sources --source-system knowledge.attack-stix --status UNREVIEWED --limit 20
//! rp-graph-review relations --source stix2.1:knowledge.attack-stix:0.1.2 --status CANDIDATE --limit 20
//! rp-graph-review approve-source --source-ref REF --trust-class OFFICIAL_PRIMARY \
//!   --license MITRE-ATTACK-License --license-status VERIFIED --reviewer user:ops --reason TEXT
//! rp-graph-review approve-relation --relation REL --reviewer user:ops --reason TEXT
//! rp-graph-review reject-relation  --relation REL --reviewer user:ops --reason TEXT
//! ~~~
//!
//! Requires `RP_PG_DSN`. There is no default DSN: silently reviewing the wrong
//! database is worse than failing.

use std::time::Duration;

use domain::kcard::{
    EntitySourceReviewStatus, KnowledgeRelationId, RelationReviewStatus, SourceLicenseStatus,
    SourceTrustClass,
};
use intel_db::knowledge_graph::EntitySourceAssessmentInput;
use serde_json::{json, Value};

fn die(code: &str, message: impl Into<String>) -> ! {
    println!(
        "{}",
        json!({"code": code, "message": message.into(), "ok": false})
    );
    std::process::exit(1);
}

fn usage_text() -> &'static str {
    "usage: rp-graph-review <command> [options]   (requires RP_PG_DSN)\n\
     \n\
     commands:\n\
     \x20 sources          [--source-system SYSTEM] [--status STATUS] [--limit N]\n\
     \x20 relations        [--source SOURCE] [--relation-type TYPE] [--status STATUS] [--limit N]\n\
     \x20 stats            [--source SOURCE]   aggregate counts, no row bodies\n\
     \x20 skill-tools      [--skill SKILL] [--source SOURCE] [--status STATUS] [--limit N]\n\
     \x20                  Skill -> SecurityTool dependency edges (USES_TOOL only)\n\
     \x20 approve-source   --source-ref REF --trust-class CLASS --license EXPR\n\
     \x20                  --license-status STATUS --reviewer ID --reason TEXT\n\
     \x20 reject-source    --source-ref REF --license-status STATUS --reviewer ID --reason TEXT\n\
     \x20 quarantine-source --source-ref REF --license-status STATUS --reviewer ID --reason TEXT\n\
     \x20 (all three accept --status to override the verb, e.g. --status UNREVIEWED)\n\
     \x20 approve-relation --relation REL --reviewer ID --reason TEXT\n\
     \x20 reject-relation  --relation REL --reviewer ID --reason TEXT\n\
     \n\
     statuses: UNREVIEWED | APPROVED | REJECTED | QUARANTINED | DEPRECATED (sources)\n\
     \x20         CANDIDATE | APPROVED | REJECTED (relations)\n\
     trust:    UNASSESSED | OFFICIAL_PRIMARY | MAINTAINER_PRIMARY | CURATED_SECONDARY | COMMUNITY | UNKNOWN\n\
     license:  UNKNOWN | DECLARED | VERIFIED | RESTRICTED | UNLICENSED\n\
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

fn limit_of(args: &[String]) -> i64 {
    flag_value(args, "--limit")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(50)
        .clamp(1, 5_000)
}

fn open_pg() -> intel_db::PgPool {
    if std::env::var("RP_PG_DSN").is_err() {
        die(
            "pg_dsn_missing",
            "RP_PG_DSN is not set; refusing to review an implicit default database",
        );
    }
    intel_db::open_pool(&intel_db::PgConfig {
        dsn: std::env::var("RP_PG_DSN").unwrap_or_default(),
        max_connections: 2,
    })
    .unwrap_or_else(|error| die("pg_connect_failed", error.to_string()))
}

fn cmd_sources(args: &[String]) -> Value {
    let status = flag_value(args, "--status").unwrap_or_else(|| "UNREVIEWED".to_string());
    let system = flag_value(args, "--source-system");
    let limit = limit_of(args);
    let pool = open_pg();
    let mut conn = pool
        .get_timeout(Duration::from_secs(10))
        .unwrap_or_else(|error| die("pg_connect_failed", error.to_string()));
    let rows = conn
        .query(
            "SELECT s.source_ref_id, s.source_system, s.source_entity_id, s.source_version,
                    s.source_state, s.canonical_uri, s.content_sha256,
                    a.review_status, a.trust_class, a.license_expression, a.license_status
             FROM knowledge_entity_sources s
             JOIN knowledge_entity_source_assessments a ON a.source_ref_id = s.source_ref_id
             WHERE ($1::text IS NULL OR s.source_system = $1)
               AND a.review_status = $2
             ORDER BY s.source_system, s.source_entity_id
             LIMIT $3",
            &[&system, &status, &limit],
        )
        .unwrap_or_else(|error| die("query_failed", error.to_string()));
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "source_ref_id": row.get::<_, String>(0),
                "source_system": row.get::<_, String>(1),
                "source_entity_id": row.get::<_, String>(2),
                "source_version": row.get::<_, String>(3),
                "source_state": row.get::<_, String>(4),
                "canonical_uri": row.get::<_, Option<String>>(5),
                "content_sha256": row.get::<_, Option<String>>(6),
                "review_status": row.get::<_, String>(7),
                "trust_class": row.get::<_, String>(8),
                "license_expression": row.get::<_, String>(9),
                "license_status": row.get::<_, String>(10),
            })
        })
        .collect();
    json!({"ok": true, "command": "sources", "limit": limit, "count": items.len(), "items": items})
}

fn cmd_relations(args: &[String]) -> Value {
    let status = flag_value(args, "--status").unwrap_or_else(|| "CANDIDATE".to_string());
    let source = flag_value(args, "--source");
    let relation_type = flag_value(args, "--relation-type");
    let limit = limit_of(args);
    let pool = open_pg();
    let mut conn = pool
        .get_timeout(Duration::from_secs(10))
        .unwrap_or_else(|error| die("pg_connect_failed", error.to_string()));
    let rows = conn
        .query(
            "SELECT r.relation_id, r.src_id, r.dst_id, r.relation_type, r.relation_source,
                    r.confidence, r.review_status,
                    (SELECT count(*) FROM knowledge_relation_evidence e
                      WHERE e.relation_id = r.relation_id) AS evidence_links
             FROM knowledge_relations r
             WHERE ($1::text IS NULL
                    OR r.relation_source = $1
                    OR r.relation_source LIKE '%:' || $1 || ':%'
                    OR r.relation_source LIKE $1 || ':%')
               AND ($2::text IS NULL OR r.relation_type = $2)
               AND r.review_status = $3
             ORDER BY r.relation_type, r.relation_id
             LIMIT $4",
            &[&source, &relation_type, &status, &limit],
        )
        .unwrap_or_else(|error| die("query_failed", error.to_string()));
    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "relation_id": row.get::<_, String>(0),
                "src_id": row.get::<_, String>(1),
                "dst_id": row.get::<_, String>(2),
                "relation_type": row.get::<_, String>(3),
                "relation_source": row.get::<_, String>(4),
                "confidence": row.get::<_, Option<f32>>(5),
                "review_status": row.get::<_, String>(6),
                "evidence_links": row.get::<_, i64>(7),
            })
        })
        .collect();
    json!({"ok": true, "command": "relations", "limit": limit, "count": items.len(), "items": items})
}

/// Skill -> SecurityTool 依赖视图。
///
/// 只取 `USES_TOOL` 且 `src` 是 skill 的边：这是映射工具的产出形态，也是
/// 审核者唯一要回答的问题——「这条技能真的要用这个工具吗」。把 `USES` 之类
/// 的通用关系混进来会让视图失去意义（那张图里有 18k 条 ATT&CK 边）。
///
/// 默认 `--status CANDIDATE`：批准过的边已经在别处可见，未审的才是待办。
/// `--skill` 接受 `skill:<name>` 或裸 `<name>`，因为调用方手里可能只有后者。
fn cmd_skill_tools(args: &[String]) -> Value {
    let status = flag_value(args, "--status").unwrap_or_else(|| "CANDIDATE".to_string());
    let source = flag_value(args, "--source");
    let skill = flag_value(args, "--skill").map(|raw| {
        let trimmed = raw.trim();
        if trimmed.starts_with("skill:") {
            trimmed.to_string()
        } else {
            format!("skill:{trimmed}")
        }
    });
    let limit = limit_of(args);
    let pool = open_pg();
    let mut conn = pool
        .get_timeout(Duration::from_secs(10))
        .unwrap_or_else(|error| die("pg_connect_failed", error.to_string()));

    let rows = conn
        .query(
            "SELECT s.canonical_key, s.entity_type, d.canonical_key, d.entity_type,
                    r.relation_type, r.relation_source, r.confidence, r.review_status,
                    (SELECT count(*) FROM knowledge_relation_evidence e
                      WHERE e.relation_id = r.relation_id) AS evidence_links
             FROM knowledge_relations r
             JOIN knowledge_entity_refs s ON s.entity_ref_id = r.src_id
             JOIN knowledge_entity_refs d ON d.entity_ref_id = r.dst_id
             WHERE r.relation_type = 'USES_TOOL'
               AND s.entity_type = 'skill'
               AND ($1::text IS NULL OR s.canonical_key = $1)
               AND r.review_status = $2
               AND ($3::text IS NULL
                    OR r.relation_source = $3
                    OR r.relation_source LIKE '%:' || $3 || ':%'
                    OR r.relation_source LIKE $3 || ':%')
             ORDER BY s.canonical_key, d.canonical_key
             LIMIT $4",
            &[&skill, &status, &source, &limit],
        )
        .unwrap_or_else(|error| die("query_failed", error.to_string()));

    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "skill": row.get::<_, String>(0),
                "tool": row.get::<_, String>(2),
                "tool_entity_type": row.get::<_, String>(3),
                "relation_type": row.get::<_, String>(4),
                "relation_source": row.get::<_, String>(5),
                "confidence": row.get::<_, Option<f32>>(6),
                "review_status": row.get::<_, String>(7),
                "evidence_links": row.get::<_, i64>(8),
            })
        })
        .collect();

    // 每个技能的依赖集合单独成行：审核是按技能进行的，不是按边。
    let mut per_skill: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for item in &items {
        let skill = item["skill"].as_str().unwrap_or_default().to_string();
        let tool = item["tool"].as_str().unwrap_or_default().to_string();
        per_skill.entry(skill).or_default().push(tool);
    }
    let skills: Vec<Value> = per_skill
        .iter()
        .map(|(skill, tools)| json!({"skill": skill, "tools": tools, "tool_count": tools.len()}))
        .collect();

    json!({
        "ok": true,
        "command": "skill-tools",
        "limit": limit,
        "count": items.len(),
        "skill_count": skills.len(),
        "items": items,
        "skills": skills,
    })
}

fn parse_trust(raw: &str) -> SourceTrustClass {
    SourceTrustClass::parse(raw).unwrap_or_else(|_| {
        die(
            "trust_class_invalid",
            format!(
                "unknown --trust-class {raw:?}; expected one of UNASSESSED, OFFICIAL_PRIMARY, \
                 MAINTAINER_PRIMARY, CURATED_SECONDARY, COMMUNITY, UNKNOWN"
            ),
        )
    })
}

fn parse_license_status(raw: &str) -> SourceLicenseStatus {
    SourceLicenseStatus::parse(raw).unwrap_or_else(|_| {
        die(
            "license_status_invalid",
            format!(
                "unknown --license-status {raw:?}; expected one of UNKNOWN, DECLARED, VERIFIED, \
                 RESTRICTED, UNLICENSED"
            ),
        )
    })
}

fn parse_source_status(raw: &str) -> EntitySourceReviewStatus {
    EntitySourceReviewStatus::parse(raw).unwrap_or_else(|_| {
        die(
            "status_invalid",
            format!(
                "unknown --status {raw:?}; expected UNREVIEWED, APPROVED, REJECTED, QUARANTINED or DEPRECATED"
            ),
        )
    })
}

fn cmd_decide_source(args: &[String], to_status: EntitySourceReviewStatus) -> Value {
    let source_ref = require(args, "--source-ref");
    let reviewer = require(args, "--reviewer");
    let reason = require(args, "--reason");
    let license_status = parse_license_status(&require(args, "--license-status"));
    // An explicit --status overrides the command verb so an operator can, for
    // example, restore a previously rejected source to UNREVIEWED.
    let to_status = match flag_value(args, "--status") {
        Some(raw) => parse_source_status(&raw),
        None => to_status,
    };
    // Reuse the reviewed values the assessment already carries unless the
    // operator states them explicitly; a rejection must not invent a license.
    let pool = open_pg();
    let mut conn = pool
        .get_timeout(Duration::from_secs(10))
        .unwrap_or_else(|error| die("pg_connect_failed", error.to_string()));
    let existing = conn
        .query_opt(
            "SELECT trust_class, license_expression FROM knowledge_entity_source_assessments
             WHERE source_ref_id = $1",
            &[&source_ref],
        )
        .unwrap_or_else(|error| die("query_failed", error.to_string()));
    let (current_trust, current_license) = match existing {
        Some(row) => (row.get::<_, String>(0), row.get::<_, String>(1)),
        None => die(
            "source_ref_unknown",
            format!("source reference {source_ref:?} has no assessment row"),
        ),
    };
    drop(conn);
    let trust_class = match flag_value(args, "--trust-class") {
        Some(raw) => parse_trust(&raw),
        None => parse_trust(&current_trust),
    };
    let license_expression = flag_value(args, "--license").unwrap_or(current_license);
    intel_db::knowledge_graph::review_entity_source(
        &pool,
        &source_ref,
        to_status,
        &EntitySourceAssessmentInput {
            trust_class,
            license_expression: license_expression.clone(),
            license_status,
        },
        &reason,
        &reviewer,
    )
    .unwrap_or_else(|error| die("review_failed", error.to_string()));
    json!({
        "ok": true,
        "command": format!("source-{}", to_status.as_str().to_ascii_lowercase()),
        "source_ref_id": source_ref,
        "to_status": to_status.as_str(),
        "trust_class": trust_class.as_str(),
        "license_expression": license_expression,
        "license_status": license_status.as_str(),
        "reviewer": reviewer,
    })
}

fn cmd_decide_relation(args: &[String], approve: bool) -> Value {
    let relation = require(args, "--relation");
    let reviewer = require(args, "--reviewer");
    let reason = require(args, "--reason");
    let pool = open_pg();
    let to_status = if approve {
        RelationReviewStatus::Approved
    } else {
        RelationReviewStatus::Rejected
    };
    let relation_id = KnowledgeRelationId::try_new(relation.clone())
        .unwrap_or_else(|error| die("relation_id_invalid", error.to_string()));
    intel_db::knowledge_graph::decide_relation(&pool, &relation_id, to_status, &reason, &reviewer)
        .unwrap_or_else(|error| die("review_failed", error.to_string()));
    json!({
        "ok": true,
        "command": if approve { "approve-relation" } else { "reject-relation" },
        "relation_id": relation,
        "to_status": to_status.as_str(),
        "reviewer": reviewer,
    })
}

fn cmd_stats(args: &[String]) -> Value {
    let source = flag_value(args, "--source");
    let pool = open_pg();
    let mut conn = pool
        .get_timeout(Duration::from_secs(10))
        .unwrap_or_else(|error| die("pg_connect_failed", error.to_string()));

    // 汇总面：审核控制台要回答"还有多少待审、来源侧是否已放行"，
    // 不需要把 21,663 条关系搬进响应。
    let totals = conn
        .query_one(
            "SELECT count(*) AS entity_total,
                    count(*) FILTER (WHERE entity_type <> 'evidence') AS graph_entities,
                    count(*) FILTER (WHERE entity_type = 'evidence') AS evidence_entities
             FROM knowledge_entity_refs",
            &[],
        )
        .unwrap_or_else(|error| die("query_failed", error.to_string()));

    let relation_rows = conn
        .query(
            // 关系侧的命名面是 `stix2.1:<plugin_id>:<version>`，但调用方
            // 手里只有 plugin_id。只认全等会让 `--source knowledge.attack-stix`
            // 静默返回空集，而同一命令下实体统计却是满的——两个面口径不一致
            // 比没有统计更危险，所以这里同时接受短名。
            "SELECT r.review_status, count(*) AS n
             FROM knowledge_relations r
             WHERE ($1::text IS NULL
                    OR r.relation_source = $1
                    OR r.relation_source LIKE '%:' || $1 || ':%'
                    OR r.relation_source LIKE $1 || ':%')
             GROUP BY r.review_status
             ORDER BY r.review_status",
            &[&source],
        )
        .unwrap_or_else(|error| die("query_failed", error.to_string()));

    let type_rows = conn
        .query(
            "SELECT r.relation_type, count(*) AS n
             FROM knowledge_relations r
             WHERE ($1::text IS NULL
                    OR r.relation_source = $1
                    OR r.relation_source LIKE '%:' || $1 || ':%'
                    OR r.relation_source LIKE $1 || ':%')
             GROUP BY r.relation_type
             ORDER BY n DESC, r.relation_type",
            &[&source],
        )
        .unwrap_or_else(|error| die("query_failed", error.to_string()));

    let entity_rows = conn
        .query(
            // 同一个 --source 值要能同时寻址两个命名面：关系侧用
            // relation_source（`stix2.1:<plugin_id>:<version>`），来源侧用
            // source_system（`<plugin_id>`）。只认一种会让过滤静默返回空集。
            "SELECT e.entity_type, count(*) AS n
             FROM knowledge_entity_refs e
             WHERE e.entity_type <> 'evidence'
               AND ($1::text IS NULL OR EXISTS (
                     SELECT 1 FROM knowledge_entity_sources s
                     WHERE s.entity_ref_id = e.entity_ref_id
                       AND (s.source_system = $1
                            OR $1 LIKE 'stix2.1:' || s.source_system || ':%')))
             GROUP BY e.entity_type
             ORDER BY n DESC, e.entity_type",
            &[&source],
        )
        .unwrap_or_else(|error| die("query_failed", error.to_string()));

    let source_rows = conn
        .query(
            "SELECT a.review_status, count(*) AS n
             FROM knowledge_entity_sources s
             JOIN knowledge_entity_source_assessments a ON a.source_ref_id = s.source_ref_id
             WHERE ($1::text IS NULL OR s.source_system = $1
                    OR $1 LIKE 'stix2.1:' || s.source_system || ':%')
             GROUP BY a.review_status
             ORDER BY a.review_status",
            &[&source],
        )
        .unwrap_or_else(|error| die("query_failed", error.to_string()));

    let by_status: serde_json::Map<String, Value> = relation_rows
        .iter()
        .map(|row| (row.get::<_, String>(0), json!(row.get::<_, i64>(1))))
        .collect();
    let by_type: serde_json::Map<String, Value> = type_rows
        .iter()
        .map(|row| (row.get::<_, String>(0), json!(row.get::<_, i64>(1))))
        .collect();
    let by_entity_type: serde_json::Map<String, Value> = entity_rows
        .iter()
        .map(|row| (row.get::<_, String>(0), json!(row.get::<_, i64>(1))))
        .collect();
    let sources_by_status: serde_json::Map<String, Value> = source_rows
        .iter()
        .map(|row| (row.get::<_, String>(0), json!(row.get::<_, i64>(1))))
        .collect();

    json!({
        "ok": true,
        "command": "stats",
        "source": source,
        "entity_total": totals.get::<_, i64>(0),
        "graph_entities": totals.get::<_, i64>(1),
        "evidence_entities": totals.get::<_, i64>(2),
        "relations_by_status": by_status,
        "relations_by_type": by_type,
        "entities_by_type": by_entity_type,
        "sources_by_status": sources_by_status,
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
        "sources" => cmd_sources(rest),
        "relations" => cmd_relations(rest),
        "stats" => cmd_stats(rest),
        "skill-tools" => cmd_skill_tools(rest),
        "approve-source" => cmd_decide_source(rest, EntitySourceReviewStatus::Approved),
        "reject-source" => cmd_decide_source(rest, EntitySourceReviewStatus::Rejected),
        "quarantine-source" => cmd_decide_source(rest, EntitySourceReviewStatus::Quarantined),
        "approve-relation" => cmd_decide_relation(rest, true),
        "reject-relation" => cmd_decide_relation(rest, false),
        _ => usage(),
    };
    println!(
        "{}",
        serde_json::to_string(&output)
            .unwrap_or_else(|error| die("output_invalid", error.to_string()))
    );
}
