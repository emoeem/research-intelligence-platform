//! Cross-authority knowledge identity references and reviewable relations.
//! Entity facts and evidence bodies remain in their owning stores.

use crate::{new_entity_id, IntelError, IntelResult, PgPool};
use domain::kcard::{
    EntitySourceReviewStatus, KnowledgeEntityRefId, KnowledgeEntityType, KnowledgeRelationId,
    RelationReviewStatus, RelationType, SourceLicenseStatus, SourceTrustClass,
};
use serde_json::Value;
use std::time::SystemTime;

#[derive(Debug, Clone)]
pub struct EntitySourceInput {
    pub source_system: String,
    pub source_entity_id: String,
    pub source_version: String,
    pub canonical_uri: Option<String>,
    pub source_commit: Option<String>,
    pub content_sha256: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EntityRefInput {
    pub entity_type: KnowledgeEntityType,
    pub canonical_key: String,
    pub source: EntitySourceInput,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeEntityRefRecord {
    pub entity_ref_id: KnowledgeEntityRefId,
    pub source_ref_id: String,
    pub entity_type: KnowledgeEntityType,
    pub canonical_key: String,
}

#[derive(Debug, Clone)]
pub struct EntitySourceAssessmentInput {
    pub trust_class: SourceTrustClass,
    pub license_expression: String,
    pub license_status: SourceLicenseStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntitySourceAssessmentRecord {
    pub source_ref_id: String,
    pub source_system: String,
    pub source_entity_id: String,
    pub source_version: String,
    pub source_state: String,
    pub canonical_uri: Option<String>,
    pub content_sha256: Option<String>,
    pub observed_at: String,
    pub review_status: EntitySourceReviewStatus,
    pub trust_class: SourceTrustClass,
    pub license_expression: String,
    pub license_status: SourceLicenseStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntitySourceReviewEvent {
    pub from_status: EntitySourceReviewStatus,
    pub to_status: EntitySourceReviewStatus,
    pub from_trust_class: SourceTrustClass,
    pub to_trust_class: SourceTrustClass,
    pub from_license_expression: String,
    pub to_license_expression: String,
    pub from_license_status: SourceLicenseStatus,
    pub to_license_status: SourceLicenseStatus,
    pub reason: String,
    pub reviewer: String,
    pub created_at: String,
}

/// Relation assertion metadata shared by the public and transactional write paths.
#[derive(Debug, Clone, Copy)]
pub struct RelationAssertion<'a> {
    pub relation_type: RelationType,
    pub evidence: Option<&'a Value>,
    pub source: &'a str,
    pub confidence: f32,
    pub valid_from: Option<SystemTime>,
    pub valid_to: Option<SystemTime>,
}

/// Atomic input for an evidence-backed Skill -> Tool mapping candidate.
#[derive(Debug, Clone)]
pub struct SkillToolMappingCandidateInput {
    pub skill: EntityRefInput,
    pub tool: EntityRefInput,
    pub evidence: EntityRefInput,
    pub evidence_metadata: Value,
    pub relation_source: String,
    pub confidence: f32,
}

/// Idempotent result of registering a Skill -> Tool candidate and its Evidence.
#[derive(Debug, Clone)]
pub struct SkillToolMappingCandidateRecord {
    pub skill: KnowledgeEntityRefRecord,
    pub tool: KnowledgeEntityRefRecord,
    pub evidence: KnowledgeEntityRefRecord,
    pub relation_id: KnowledgeRelationId,
    pub relation_created: bool,
    pub evidence_link_created: bool,
}

/// Atomic input for a Skill -> Vulnerability/Template/POC/Knowledge reference.
#[derive(Debug, Clone)]
pub struct SkillEntityReferenceCandidateInput {
    pub skill: EntityRefInput,
    pub target: EntityRefInput,
    pub evidence: EntityRefInput,
    pub relation_type: RelationType,
    pub evidence_metadata: Value,
    pub relation_source: String,
    pub confidence: f32,
}

/// Idempotent result of an evidence-backed Skill -> entity candidate.
#[derive(Debug, Clone)]
pub struct SkillEntityReferenceCandidateRecord {
    pub skill: KnowledgeEntityRefRecord,
    pub target: KnowledgeEntityRefRecord,
    pub evidence: KnowledgeEntityRefRecord,
    pub relation_id: KnowledgeRelationId,
    pub relation_created: bool,
    pub evidence_link_created: bool,
}

/// Register a Skill, typed target and immutable Skill-body Evidence, then add
/// one candidate relation atomically. Only the semantic relation pairings
/// `security_tool/USES_TOOL` and other supported entity types/`REFERENCES` are
/// accepted. No relation or source assessment is approved by this function.
pub fn add_skill_entity_reference_candidate(
    pool: &PgPool,
    input: &SkillEntityReferenceCandidateInput,
) -> IntelResult<SkillEntityReferenceCandidateRecord> {
    let target_type = input.target.entity_type;
    let valid_target = matches!(
        target_type,
        KnowledgeEntityType::SecurityTool
            | KnowledgeEntityType::Vulnerability
            | KnowledgeEntityType::DetectionTemplate
            | KnowledgeEntityType::Poc
            | KnowledgeEntityType::KnowledgeCard
            | KnowledgeEntityType::TechnicalDocument
    );
    let expected_relation = if target_type == KnowledgeEntityType::SecurityTool {
        RelationType::UsesTool
    } else {
        RelationType::References
    };
    if input.skill.entity_type != KnowledgeEntityType::Skill
        || !valid_target
        || input.evidence.entity_type != KnowledgeEntityType::Evidence
        || input.relation_type != expected_relation
    {
        return Err(IntelError::Invalid(
            "invalid Skill mapping entity/relation types; security_tool requires USES_TOOL, other targets require REFERENCES".to_string(),
        ));
    }
    if input.relation_source.trim().is_empty() {
        return Err(IntelError::Invalid(
            "relation source must be non-empty".to_string(),
        ));
    }
    let mut conn = pool.get()?;
    let mut tx = conn.transaction()?;
    let skill = register_entity_ref_tx(&mut tx, &input.skill)?;
    let target = register_entity_ref_tx(&mut tx, &input.target)?;
    let evidence = register_entity_ref_tx(&mut tx, &input.evidence)?;
    let (relation_id, relation_created) = add_relation_tx(
        &mut tx,
        skill.entity_ref_id.as_str(),
        target.entity_ref_id.as_str(),
        RelationAssertion {
            relation_type: input.relation_type,
            evidence: Some(&input.evidence_metadata),
            source: &input.relation_source,
            confidence: input.confidence,
            valid_from: None,
            valid_to: None,
        },
    )?;
    let relation_status: String = tx
        .query_one(
            "SELECT review_status FROM knowledge_relations WHERE relation_id=$1 FOR UPDATE",
            &[&relation_id.as_str()],
        )?
        .get(0);
    if relation_status != "CANDIDATE" {
        return Err(IntelError::Invalid(format!(
            "refusing to attach a generated Skill mapping to a non-candidate relation ({relation_status})"
        )));
    }
    let evidence_link_created = link_relation_evidence_tx(
        &mut tx,
        &relation_id,
        &evidence.entity_ref_id,
        &evidence.source_ref_id,
        RelationEvidenceRole::Supports,
    )?;
    tx.commit()?;
    Ok(SkillEntityReferenceCandidateRecord {
        skill,
        target,
        evidence,
        relation_id,
        relation_created,
        evidence_link_created,
    })
}

/// Register all three identities, create a `USES_TOOL` candidate and attach the
/// immutable Skill-body Evidence in one PostgreSQL transaction. Nothing is
/// approved here; source assessment and relation review remain separate gates.
pub fn add_skill_tool_mapping_candidate(
    pool: &PgPool,
    input: &SkillToolMappingCandidateInput,
) -> IntelResult<SkillToolMappingCandidateRecord> {
    if input.skill.entity_type != KnowledgeEntityType::Skill
        || input.tool.entity_type != KnowledgeEntityType::SecurityTool
        || input.evidence.entity_type != KnowledgeEntityType::Evidence
    {
        return Err(IntelError::Invalid(
            "Skill mapping endpoints must be skill, security_tool and evidence entities"
                .to_string(),
        ));
    }
    if input.relation_source.trim().is_empty() {
        return Err(IntelError::Invalid(
            "relation source must be non-empty".to_string(),
        ));
    }
    let mut conn = pool.get()?;
    let mut tx = conn.transaction()?;
    let skill = register_entity_ref_tx(&mut tx, &input.skill)?;
    let tool = register_entity_ref_tx(&mut tx, &input.tool)?;
    let evidence = register_entity_ref_tx(&mut tx, &input.evidence)?;
    let (relation_id, relation_created) = add_relation_tx(
        &mut tx,
        skill.entity_ref_id.as_str(),
        tool.entity_ref_id.as_str(),
        RelationAssertion {
            relation_type: RelationType::UsesTool,
            evidence: Some(&input.evidence_metadata),
            source: &input.relation_source,
            confidence: input.confidence,
            valid_from: None,
            valid_to: None,
        },
    )?;
    let relation_status: String = tx
        .query_one(
            "SELECT review_status FROM knowledge_relations WHERE relation_id=$1 FOR UPDATE",
            &[&relation_id.as_str()],
        )?
        .get(0);
    if relation_status != "CANDIDATE" {
        return Err(IntelError::Invalid(format!(
            "refusing to attach a generated Skill mapping to a non-candidate relation ({relation_status})"
        )));
    }
    let evidence_link_created = link_relation_evidence_tx(
        &mut tx,
        &relation_id,
        &evidence.entity_ref_id,
        &evidence.source_ref_id,
        RelationEvidenceRole::Supports,
    )?;
    tx.commit()?;
    Ok(SkillToolMappingCandidateRecord {
        skill,
        tool,
        evidence,
        relation_id,
        relation_created,
        evidence_link_created,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationEvidenceRole {
    Supports,
    Contradicts,
    Context,
}

impl RelationEvidenceRole {
    fn as_str(self) -> &'static str {
        match self {
            Self::Supports => "supports",
            Self::Contradicts => "contradicts",
            Self::Context => "context",
        }
    }
}

/// Register a stable identity and one immutable source snapshot.
pub fn register_entity_ref(
    pool: &PgPool,
    input: &EntityRefInput,
) -> IntelResult<KnowledgeEntityRefRecord> {
    validate_entity_ref_input(input)?;
    let mut conn = pool.get()?;
    let mut tx = conn.transaction()?;
    let record = register_entity_ref_tx(&mut tx, input)?;
    tx.commit()?;
    Ok(record)
}

pub(crate) fn register_entity_ref_tx(
    tx: &mut postgres::Transaction<'_>,
    input: &EntityRefInput,
) -> IntelResult<KnowledgeEntityRefRecord> {
    validate_entity_ref_input(input)?;

    let proposed_id = if input.entity_type == KnowledgeEntityType::KnowledgeCard {
        input.canonical_key.clone()
    } else {
        new_entity_id("ker-")
    };
    tx.execute(
        "INSERT INTO knowledge_entity_refs (entity_ref_id, entity_type, canonical_key)
         VALUES ($1,$2,$3) ON CONFLICT (entity_type,canonical_key) DO NOTHING",
        &[
            &proposed_id,
            &input.entity_type.as_str(),
            &input.canonical_key,
        ],
    )?;
    let entity_ref_id: String = tx
        .query_one(
            "SELECT entity_ref_id FROM knowledge_entity_refs
             WHERE entity_type=$1 AND canonical_key=$2",
            &[&input.entity_type.as_str(), &input.canonical_key],
        )?
        .get(0);

    let proposed_source_ref_id = new_entity_id("kesrc-");
    tx.execute(
        "INSERT INTO knowledge_entity_sources (
             source_ref_id, entity_ref_id, source_system, source_entity_id,
             source_version, canonical_uri, source_commit, content_sha256
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
         ON CONFLICT (entity_ref_id,source_system,source_entity_id,source_version) DO NOTHING",
        &[
            &proposed_source_ref_id,
            &entity_ref_id,
            &input.source.source_system,
            &input.source.source_entity_id,
            &input.source.source_version,
            &input.source.canonical_uri,
            &input.source.source_commit,
            &input.source.content_sha256,
        ],
    )?;
    let row = tx.query_one(
        "SELECT source_ref_id, canonical_uri, source_commit, content_sha256
         FROM knowledge_entity_sources
         WHERE entity_ref_id=$1 AND source_system=$2 AND source_entity_id=$3 AND source_version=$4",
        &[
            &entity_ref_id,
            &input.source.source_system,
            &input.source.source_entity_id,
            &input.source.source_version,
        ],
    )?;
    let source_ref_id: String = row.get(0);
    if row.get::<_, Option<String>>(1) != input.source.canonical_uri
        || row.get::<_, Option<String>>(2) != input.source.source_commit
        || row.get::<_, Option<String>>(3) != input.source.content_sha256
    {
        return Err(IntelError::Invalid(
            "source snapshot identity is immutable; use a new source_version for changed metadata"
                .to_string(),
        ));
    }
    tx.execute(
        "INSERT INTO knowledge_entity_source_assessments (source_ref_id)
         VALUES ($1) ON CONFLICT (source_ref_id) DO NOTHING",
        &[&source_ref_id],
    )?;

    Ok(KnowledgeEntityRefRecord {
        entity_ref_id: KnowledgeEntityRefId::try_new(entity_ref_id)?,
        source_ref_id,
        entity_type: input.entity_type,
        canonical_key: input.canonical_key.clone(),
    })
}

fn validate_entity_ref_input(input: &EntityRefInput) -> IntelResult<()> {
    for (field, value) in [
        ("canonical_key", input.canonical_key.as_str()),
        ("source_system", input.source.source_system.as_str()),
        ("source_entity_id", input.source.source_entity_id.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(IntelError::Invalid(format!("{field} must be non-empty")));
        }
    }
    if input.source.source_version.trim().is_empty() && input.source.source_version.as_str() != "" {
        return Err(IntelError::Invalid(
            "source_version cannot contain only whitespace".to_string(),
        ));
    }
    if let Some(uri) = &input.source.canonical_uri {
        if uri.trim().is_empty() {
            return Err(IntelError::Invalid(
                "canonical_uri cannot be empty when present".to_string(),
            ));
        }
    }
    if let Some(commit) = &input.source.source_commit {
        if commit.trim().is_empty() {
            return Err(IntelError::Invalid(
                "source_commit cannot be empty when present".to_string(),
            ));
        }
    }
    if let Some(hash) = &input.source.content_sha256 {
        if hash.len() != 64
            || !hash
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(IntelError::Invalid(
                "content_sha256 must be 64 lowercase hexadecimal characters".to_string(),
            ));
        }
    }
    Ok(())
}

/// Read the current source snapshot and its separate reviewer assessment.
pub fn get_entity_source_assessment(
    pool: &PgPool,
    source_ref_id: &str,
) -> IntelResult<EntitySourceAssessmentRecord> {
    let mut conn = pool.get()?;
    let row = conn.query_opt(
        "SELECT s.source_ref_id, s.source_system, s.source_entity_id, s.source_version,
                s.source_state, s.canonical_uri, s.content_sha256, s.observed_at,
                a.review_status, a.trust_class, a.license_expression, a.license_status
         FROM knowledge_entity_sources s
         JOIN knowledge_entity_source_assessments a ON a.source_ref_id=s.source_ref_id
         WHERE s.source_ref_id=$1",
        &[&source_ref_id],
    )?;
    let Some(row) = row else {
        return Err(IntelError::Invalid(format!(
            "knowledge source reference {source_ref_id} not found"
        )));
    };
    let observed_at: SystemTime = row.get(7);
    let parse_error = |error: domain::error::DomainError| IntelError::Invalid(error.to_string());
    Ok(EntitySourceAssessmentRecord {
        source_ref_id: row.get(0),
        source_system: row.get(1),
        source_entity_id: row.get(2),
        source_version: row.get(3),
        source_state: row.get(4),
        canonical_uri: row.get(5),
        content_sha256: row.get(6),
        observed_at: crate::document_repo::timestamp_to_string(observed_at),
        review_status: EntitySourceReviewStatus::parse(&row.get::<_, String>(8))
            .map_err(parse_error)?,
        trust_class: SourceTrustClass::parse(&row.get::<_, String>(9)).map_err(parse_error)?,
        license_expression: row.get(10),
        license_status: SourceLicenseStatus::parse(&row.get::<_, String>(11))
            .map_err(parse_error)?,
    })
}

/// Read append-only source assessment history in decision order.
pub fn entity_source_review_history(
    pool: &PgPool,
    source_ref_id: &str,
) -> IntelResult<Vec<EntitySourceReviewEvent>> {
    let mut conn = pool.get()?;
    let rows = conn.query(
        "SELECT from_status, to_status, from_trust_class, to_trust_class,
                from_license_expression, to_license_expression, from_license_status,
                to_license_status, reason, reviewer, created_at
         FROM knowledge_entity_source_review_log
         WHERE source_ref_id=$1 ORDER BY created_at, review_id",
        &[&source_ref_id],
    )?;
    rows.into_iter()
        .map(|row| {
            let created_at: SystemTime = row.get(10);
            let parse_error =
                |error: domain::error::DomainError| IntelError::Invalid(error.to_string());
            Ok(EntitySourceReviewEvent {
                from_status: EntitySourceReviewStatus::parse(&row.get::<_, String>(0))
                    .map_err(parse_error)?,
                to_status: EntitySourceReviewStatus::parse(&row.get::<_, String>(1))
                    .map_err(parse_error)?,
                from_trust_class: SourceTrustClass::parse(&row.get::<_, String>(2))
                    .map_err(parse_error)?,
                to_trust_class: SourceTrustClass::parse(&row.get::<_, String>(3))
                    .map_err(parse_error)?,
                from_license_expression: row.get(4),
                to_license_expression: row.get(5),
                from_license_status: SourceLicenseStatus::parse(&row.get::<_, String>(6))
                    .map_err(parse_error)?,
                to_license_status: SourceLicenseStatus::parse(&row.get::<_, String>(7))
                    .map_err(parse_error)?,
                reason: row.get(8),
                reviewer: row.get(9),
                created_at: crate::document_repo::timestamp_to_string(created_at),
            })
        })
        .collect()
}

/// Add a relation between registered entity references. New relations are always
/// candidates; evidence linkage and an explicit review are separate operations.
pub fn add_entity_relation(
    pool: &PgPool,
    src: &KnowledgeEntityRefId,
    dst: &KnowledgeEntityRefId,
    relation_type: RelationType,
    evidence: Option<&Value>,
    source: &str,
    confidence: f32,
) -> IntelResult<(KnowledgeRelationId, bool)> {
    add_entity_relation_with_validity(
        pool,
        src,
        dst,
        RelationAssertion {
            relation_type,
            evidence,
            source,
            confidence,
            valid_from: None,
            valid_to: None,
        },
    )
}

pub fn add_entity_relation_with_validity(
    pool: &PgPool,
    src: &KnowledgeEntityRefId,
    dst: &KnowledgeEntityRefId,
    relation: RelationAssertion<'_>,
) -> IntelResult<(KnowledgeRelationId, bool)> {
    let mut conn = pool.get()?;
    let mut tx = conn.transaction()?;
    let result = add_relation_tx(&mut tx, src.as_str(), dst.as_str(), relation)?;
    tx.commit()?;
    Ok(result)
}

pub(crate) fn add_relation_tx(
    tx: &mut postgres::Transaction<'_>,
    src: &str,
    dst: &str,
    relation: RelationAssertion<'_>,
) -> IntelResult<(KnowledgeRelationId, bool)> {
    if src == dst {
        return Err(IntelError::Invalid(
            "a knowledge relation must connect distinct entity references".to_string(),
        ));
    }
    if !(0.0..=1.0).contains(&relation.confidence) {
        return Err(IntelError::Invalid(
            "confidence must be within [0,1]".to_string(),
        ));
    }
    if relation.source.trim().is_empty() {
        return Err(IntelError::Invalid(
            "relation source must be non-empty".to_string(),
        ));
    }
    if matches!(
        (relation.valid_from, relation.valid_to),
        (Some(start), Some(end)) if end < start
    ) {
        return Err(IntelError::Invalid(
            "relation valid_to must be greater than or equal to valid_from".to_string(),
        ));
    }

    let proposed_id = new_entity_id("krel-");
    let inserted = tx.query_opt(
        "INSERT INTO knowledge_relations (
             relation_id, src_id, dst_id, relation_type, relation_evidence,
             relation_source, confidence, review_status, valid_from, valid_to
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,'CANDIDATE',$8,$9)
         ON CONFLICT (src_id,dst_id,relation_type) DO NOTHING
         RETURNING relation_id",
        &[
            &proposed_id,
            &src,
            &dst,
            &relation.relation_type.as_str(),
            &relation.evidence.cloned().unwrap_or(Value::Null),
            &relation.source,
            &relation.confidence,
            &relation.valid_from,
            &relation.valid_to,
        ],
    )?;
    let (id, created) = match inserted {
        Some(row) => (row.get::<_, String>(0), true),
        None => (
            tx.query_one(
                "SELECT relation_id FROM knowledge_relations
                 WHERE src_id=$1 AND dst_id=$2 AND relation_type=$3",
                &[&src, &dst, &relation.relation_type.as_str()],
            )?
            .get(0),
            false,
        ),
    };
    Ok((KnowledgeRelationId::try_new(id)?, created))
}

/// Attach one immutable, content-addressed Evidence source snapshot to a relation.
pub fn link_relation_evidence(
    pool: &PgPool,
    relation_id: &KnowledgeRelationId,
    evidence_ref_id: &KnowledgeEntityRefId,
    evidence_source_ref_id: &str,
    role: RelationEvidenceRole,
) -> IntelResult<bool> {
    let mut conn = pool.get()?;
    let mut tx = conn.transaction()?;
    let inserted = link_relation_evidence_tx(
        &mut tx,
        relation_id,
        evidence_ref_id,
        evidence_source_ref_id,
        role,
    )?;
    tx.commit()?;
    Ok(inserted)
}

fn link_relation_evidence_tx(
    tx: &mut postgres::Transaction<'_>,
    relation_id: &KnowledgeRelationId,
    evidence_ref_id: &KnowledgeEntityRefId,
    evidence_source_ref_id: &str,
    role: RelationEvidenceRole,
) -> IntelResult<bool> {
    if evidence_source_ref_id.trim().is_empty() {
        return Err(IntelError::Invalid(
            "evidence_source_ref_id must be non-empty".to_string(),
        ));
    }
    let source = tx.query_opt(
        "SELECT s.content_sha256, s.canonical_uri, s.source_state
         FROM knowledge_entity_sources s
         JOIN knowledge_entity_refs e ON e.entity_ref_id=s.entity_ref_id
         WHERE s.source_ref_id=$1 AND e.entity_ref_id=$2 AND e.entity_type='evidence'",
        &[&evidence_source_ref_id, &evidence_ref_id.as_str()],
    )?;
    let Some(source) = source else {
        return Err(IntelError::Invalid(
            "evidence source reference is missing or is not an evidence entity".to_string(),
        ));
    };
    let hash: Option<String> = source.get(0);
    let uri: Option<String> = source.get(1);
    let state: String = source.get(2);
    if hash.is_none() || uri.as_deref().is_none_or(str::is_empty) || state != "CURRENT" {
        return Err(IntelError::Invalid(
            "relation evidence requires a current source snapshot with URI and SHA-256".to_string(),
        ));
    }
    let inserted = tx.execute(
        "INSERT INTO knowledge_relation_evidence (
             relation_id, evidence_entity_ref_id, evidence_source_ref_id, evidence_role
         ) VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING",
        &[
            &relation_id.as_str(),
            &evidence_ref_id.as_str(),
            &evidence_source_ref_id,
            &role.as_str(),
        ],
    )?;
    Ok(inserted == 1)
}

/// Record a reviewed source assessment without changing the immutable snapshot.
pub fn review_entity_source(
    pool: &PgPool,
    source_ref_id: &str,
    to_status: EntitySourceReviewStatus,
    assessment: &EntitySourceAssessmentInput,
    reason: &str,
    reviewer: &str,
) -> IntelResult<()> {
    if source_ref_id.trim().is_empty()
        || reason.trim().is_empty()
        || reviewer.trim().is_empty()
        || assessment.license_expression.trim().is_empty()
    {
        return Err(IntelError::Invalid(
            "source review requires a source reference, license expression, reason and reviewer"
                .to_string(),
        ));
    }
    if to_status == EntitySourceReviewStatus::Approved
        && assessment.trust_class == SourceTrustClass::Unassessed
    {
        return Err(IntelError::Invalid(
            "source approval requires an assessed trust class".to_string(),
        ));
    }

    let mut conn = pool.get()?;
    let mut tx = conn.transaction()?;
    let row = tx.query_opt(
        "SELECT s.source_state, s.canonical_uri, s.content_sha256, e.entity_type,
                a.review_status, a.trust_class, a.license_expression, a.license_status
         FROM knowledge_entity_sources s
         JOIN knowledge_entity_refs e ON e.entity_ref_id=s.entity_ref_id
         JOIN knowledge_entity_source_assessments a ON a.source_ref_id=s.source_ref_id
         WHERE s.source_ref_id=$1 FOR UPDATE OF a",
        &[&source_ref_id],
    )?;
    let Some(row) = row else {
        return Err(IntelError::Invalid(format!(
            "knowledge source reference {source_ref_id} not found"
        )));
    };
    let source_state: String = row.get(0);
    let canonical_uri: Option<String> = row.get(1);
    let content_sha256: Option<String> = row.get(2);
    let entity_type: String = row.get(3);
    let from_status: String = row.get(4);
    let from_trust_class: String = row.get(5);
    let from_license_expression: String = row.get(6);
    let from_license_status: String = row.get(7);

    if to_status == EntitySourceReviewStatus::Approved {
        if source_state != "CURRENT" {
            return Err(IntelError::Invalid(
                "source approval requires a current source snapshot".to_string(),
            ));
        }
        if entity_type == KnowledgeEntityType::Evidence.as_str()
            && (canonical_uri.as_deref().is_none_or(str::is_empty) || content_sha256.is_none())
        {
            return Err(IntelError::Invalid(
                "Evidence source approval requires a URI and SHA-256".to_string(),
            ));
        }
    }

    tx.execute(
        "UPDATE knowledge_entity_source_assessments
         SET review_status=$2, trust_class=$3, license_expression=$4,
             license_status=$5, updated_at=now()
         WHERE source_ref_id=$1",
        &[
            &source_ref_id,
            &to_status.as_str(),
            &assessment.trust_class.as_str(),
            &assessment.license_expression,
            &assessment.license_status.as_str(),
        ],
    )?;
    tx.execute(
        "INSERT INTO knowledge_entity_source_review_log (
             source_ref_id, from_status, to_status, from_trust_class, to_trust_class,
             from_license_expression, to_license_expression, from_license_status,
             to_license_status, reason, reviewer
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        &[
            &source_ref_id,
            &from_status,
            &to_status.as_str(),
            &from_trust_class,
            &assessment.trust_class.as_str(),
            &from_license_expression,
            &assessment.license_expression,
            &from_license_status,
            &assessment.license_status.as_str(),
            &reason,
            &reviewer,
        ],
    )?;

    if from_status == EntitySourceReviewStatus::Approved.as_str()
        && to_status != EntitySourceReviewStatus::Approved
        && entity_type == KnowledgeEntityType::Evidence.as_str()
    {
        let next_relation_status = match to_status {
            EntitySourceReviewStatus::Rejected => RelationReviewStatus::Rejected,
            EntitySourceReviewStatus::Deprecated => RelationReviewStatus::Deprecated,
            _ => RelationReviewStatus::Candidate,
        };
        let relations = tx.query(
            "SELECT r.relation_id, r.review_status
             FROM knowledge_relations r
             JOIN knowledge_relation_evidence re ON re.relation_id=r.relation_id
             WHERE re.evidence_source_ref_id=$1 AND r.review_status='APPROVED'
             FOR UPDATE OF r",
            &[&source_ref_id],
        )?;
        for relation in relations {
            let relation_id: String = relation.get(0);
            let relation_from_status: String = relation.get(1);
            tx.execute(
                "UPDATE knowledge_relations SET review_status=$2 WHERE relation_id=$1",
                &[&relation_id, &next_relation_status.as_str()],
            )?;
            tx.execute(
                "INSERT INTO knowledge_relation_review_log (
                     relation_id, from_status, to_status, reason, reviewer
                 ) VALUES ($1,$2,$3,$4,$5)",
                &[
                    &relation_id,
                    &relation_from_status,
                    &next_relation_status.as_str(),
                    &format!(
                        "Evidence source {source_ref_id} changed from APPROVED to {}: {reason}",
                        to_status.as_str()
                    ),
                    &reviewer,
                ],
            )?;
        }
    }

    tx.commit()?;
    Ok(())
}

/// Change a relation's review state and append an immutable reviewer decision.
pub fn decide_relation(
    pool: &PgPool,
    relation_id: &KnowledgeRelationId,
    to_status: RelationReviewStatus,
    reason: &str,
    reviewer: &str,
) -> IntelResult<()> {
    if reason.trim().is_empty() || reviewer.trim().is_empty() {
        return Err(IntelError::Invalid(
            "relation review requires a reason and reviewer".to_string(),
        ));
    }
    let mut conn = pool.get()?;
    let mut tx = conn.transaction()?;
    let row = tx.query_opt(
        "SELECT review_status, confidence FROM knowledge_relations
         WHERE relation_id=$1 FOR UPDATE",
        &[&relation_id.as_str()],
    )?;
    let Some(row) = row else {
        return Err(IntelError::Invalid(format!(
            "knowledge relation {} not found",
            relation_id.as_str()
        )));
    };
    let from_status: String = row.get(0);
    let confidence: Option<f32> = row.get(1);
    if to_status == RelationReviewStatus::Approved {
        if confidence.is_none() {
            return Err(IntelError::Invalid(
                "relation approval requires a confidence value".to_string(),
            ));
        }
        let evidence_count: i64 = tx
            .query_one(
                "SELECT COUNT(*) FROM knowledge_relation_evidence re
             JOIN knowledge_entity_sources s ON s.source_ref_id=re.evidence_source_ref_id
             JOIN knowledge_entity_source_assessments a ON a.source_ref_id=s.source_ref_id
             WHERE re.relation_id=$1 AND s.source_state='CURRENT'
               AND s.content_sha256 IS NOT NULL AND s.canonical_uri IS NOT NULL
               AND a.review_status='APPROVED'",
                &[&relation_id.as_str()],
            )?
            .get(0);
        if evidence_count == 0 {
            return Err(IntelError::Invalid(
                "relation approval requires at least one current, hashed Evidence source"
                    .to_string(),
            ));
        }
    }
    tx.execute(
        "UPDATE knowledge_relations SET review_status=$2 WHERE relation_id=$1",
        &[&relation_id.as_str(), &to_status.as_str()],
    )?;
    tx.execute(
        "INSERT INTO knowledge_relation_review_log (
             relation_id, from_status, to_status, reason, reviewer
         ) VALUES ($1,$2,$3,$4,$5)",
        &[
            &relation_id.as_str(),
            &from_status,
            &to_status.as_str(),
            &reason,
            &reviewer,
        ],
    )?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// STIX 2.1 → RIP 身份图谱投影（metadata-only，全部关系保持 CANDIDATE）
// ---------------------------------------------------------------------------

const STIX_MAX_OBJECTS: usize = 50_000;

/// 一次投影的权威来源描述。所有字段都进入每条实体/关系的溯源面。
#[derive(Debug, Clone)]
pub struct StixProjectionSource {
    pub source_system: String,
    pub source_version: String,
    pub source_commit: String,
    pub source_uri: String,
    pub bundle_sha256: String,
    pub license_identifier: String,
    pub attribution_text: Option<String>,
}

/// 投影结果。只统计，不隐藏：每个被丢弃的对象都能在某个计数里被解释。
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct StixProjectionReport {
    pub input_objects: u64,
    pub mapped_entities: u64,
    pub candidate_relations_created: u64,
    pub candidate_relations_reused: u64,
    pub reviewed_relations_skipped: u64,
    pub evidence_links_created: u64,
    pub unsupported_relationships: u64,
    pub unresolved_endpoints: u64,
    pub inactive_endpoint_relationships_skipped: u64,
    pub revoked_or_deprecated_objects_skipped: u64,
}

fn is_lowercase_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn stix_entity_type(object_type: &str) -> Option<KnowledgeEntityType> {
    match object_type {
        "attack-pattern" => Some(KnowledgeEntityType::AttackPattern),
        "vulnerability" => Some(KnowledgeEntityType::Vulnerability),
        "malware" => Some(KnowledgeEntityType::Malware),
        "tool" => Some(KnowledgeEntityType::SecurityTool),
        "intrusion-set" => Some(KnowledgeEntityType::ThreatActor),
        "indicator" => Some(KnowledgeEntityType::Indicator),
        "course-of-action" => Some(KnowledgeEntityType::CourseOfAction),
        "campaign" => Some(KnowledgeEntityType::Campaign),
        "x-mitre-detection-strategy" => Some(KnowledgeEntityType::DetectionStrategy),
        _ => None,
    }
}

/// 返回 (`RIP 关系类型`, 是否需要反转端点)。反转是 STIX 与 RIP 语义方向不同所致的
/// 必要转换，不是可选项：`mitigates` 与 `revoked-by` 都在此反转。
fn stix_relation_type(
    relationship_type: &str,
    dst_type: KnowledgeEntityType,
) -> Option<(RelationType, bool)> {
    match relationship_type {
        "exploits" => Some((RelationType::Exploits, false)),
        "detects" => Some((RelationType::Detects, false)),
        "mitigates" => Some((RelationType::MitigatedBy, true)),
        "targets" => Some((RelationType::Affects, false)),
        "derived-from" | "related-to" | "indicates" | "variant-of" | "part-of" | "member-of"
        | "hosts" | "located-at" | "communicates-with" => Some((RelationType::RelatedTo, false)),
        "subtechnique-of" => Some((RelationType::SubtechniqueOf, false)),
        "remediates" => Some((RelationType::Fixes, false)),
        "attributed-to" => Some((RelationType::References, false)),
        "duplicate-of" => Some((RelationType::SameContent, false)),
        "revoked-by" => Some((RelationType::Supersedes, true)),
        "uses" => Some((
            if dst_type == KnowledgeEntityType::SecurityTool {
                RelationType::UsesTool
            } else {
                RelationType::Uses
            },
            false,
        )),
        _ => None,
    }
}

/// 确定性序列化：对象键按字典序排列，保证同一输入永远得到同一 SHA-256。
fn canonical_json(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String((*key).clone()).to_string());
                out.push(':');
                canonical_json(&map[*key], out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                canonical_json(item, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn canonical_sha256(value: &Value) -> String {
    use sha2::{Digest, Sha256};
    let mut buffer = String::new();
    canonical_json(value, &mut buffer);
    let mut hasher = Sha256::new();
    hasher.update(buffer.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn stix_canonical_key(object: &Value, object_id: &str, object_type: &str) -> String {
    let external_id = object
        .get("external_references")
        .and_then(Value::as_array)
        .and_then(|references| {
            references.iter().find_map(|reference| {
                if reference.get("source_name").and_then(Value::as_str) == Some("mitre-attack") {
                    reference
                        .get("external_id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                } else {
                    None
                }
            })
        })
        .or_else(|| {
            object
                .get("x_mitre_id")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    let _ = object_type;
    external_id.unwrap_or_else(|| object_id.to_string())
}

struct ProjectedEntityPlan {
    entity_type: KnowledgeEntityType,
    canonical_key: String,
    source_entity_id: String,
    canonical_uri: String,
    content_sha256: String,
}

/// 把一批已解码的 STIX 2.1 图谱对象投影成 RIP 实体身份 + CANDIDATE 关系。
///
/// 契约：
/// - 只写元数据（类型 / STIX 标识 / 规范键 / 内容哈希），绝不写 name/description 等正文；
/// - 所有关系一律 `CANDIDATE`，本函数从不批准任何实体或关系；
/// - 缺失或不受支持的端点只计数，绝不伪造端点；
/// - 已存在的关系按 `(src,dst,relation_type)` 复用，重投幂等。
pub fn project_stix_relationship_candidates(
    pool: &PgPool,
    source: &StixProjectionSource,
    objects: &[Value],
) -> IntelResult<StixProjectionReport> {
    if !is_lowercase_sha256(&source.bundle_sha256) {
        return Err(IntelError::Invalid(
            "bundle_sha256 must be 64 lowercase hexadecimal characters".to_string(),
        ));
    }
    for (field, value) in [
        ("source_system", source.source_system.as_str()),
        ("source_version", source.source_version.as_str()),
        ("source_commit", source.source_commit.as_str()),
        ("source_uri", source.source_uri.as_str()),
        ("license_identifier", source.license_identifier.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(IntelError::Invalid(format!("{field} must be non-empty")));
        }
    }
    if objects.is_empty() || objects.len() > STIX_MAX_OBJECTS {
        return Err(IntelError::Invalid(format!(
            "STIX projection accepts 1..={STIX_MAX_OBJECTS} objects, received {}",
            objects.len()
        )));
    }

    let mut report = StixProjectionReport {
        input_objects: objects.len() as u64,
        ..StixProjectionReport::default()
    };

    #[derive(Clone, Copy)]
    struct Endpoint {
        index: usize,
        entity_type: KnowledgeEntityType,
        active: bool,
    }

    let mut endpoints: std::collections::HashMap<String, Endpoint> =
        std::collections::HashMap::new();
    let mut entity_plans: Vec<ProjectedEntityPlan> = Vec::new();
    let mut entity_key_to_plan: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();
    let mut relationships: Vec<&Value> = Vec::new();

    for object in objects {
        let Some(map) = object.as_object() else {
            return Err(IntelError::Invalid(
                "every STIX graph object must be a JSON object".to_string(),
            ));
        };
        let object_type = map.get("type").and_then(Value::as_str).ok_or_else(|| {
            IntelError::Invalid("STIX graph object is missing a string type".to_string())
        })?;
        let object_id = map.get("id").and_then(Value::as_str).ok_or_else(|| {
            IntelError::Invalid("STIX graph object is missing a string id".to_string())
        })?;
        if object_id.trim().is_empty() {
            return Err(IntelError::Invalid(
                "STIX graph object id must be non-empty".to_string(),
            ));
        }
        let expected_prefix = format!("{object_type}--");
        if !object_id.starts_with(&expected_prefix) {
            return Err(IntelError::Invalid(format!(
                "STIX object id {object_id} does not match its type prefix {expected_prefix}"
            )));
        }
        if endpoints.contains_key(object_id) {
            return Err(IntelError::Invalid(format!(
                "duplicate STIX object id {object_id}"
            )));
        }

        let active = !map.get("revoked").and_then(Value::as_bool).unwrap_or(false)
            && !map
                .get("x_mitre_deprecated")
                .and_then(Value::as_bool)
                .unwrap_or(false);

        if object_type == "relationship" {
            if !active {
                report.revoked_or_deprecated_objects_skipped += 1;
                continue;
            }
            relationships.push(object);
            continue;
        }

        let Some(entity_type) = stix_entity_type(object_type) else {
            // 不在图谱白名单内的 STIX 类型：既不建实体也不计为关系失败。
            continue;
        };
        if !active {
            report.revoked_or_deprecated_objects_skipped += 1;
            // 记录为非活跃端点，使引用它的关系落入 inactive 计数而不是 unresolved。
            endpoints.insert(
                object_id.to_string(),
                Endpoint {
                    index: usize::MAX,
                    entity_type,
                    active: false,
                },
            );
            continue;
        }

        let canonical_key = stix_canonical_key(object, object_id, object_type);
        let dedupe = (entity_type.as_str().to_string(), canonical_key.clone());
        let plan_index = match entity_key_to_plan.get(&dedupe) {
            Some(index) => *index,
            None => {
                let index = entity_plans.len();
                entity_plans.push(ProjectedEntityPlan {
                    entity_type,
                    canonical_key: canonical_key.clone(),
                    source_entity_id: object_id.to_string(),
                    canonical_uri: format!(
                        "{}#{}",
                        source.source_uri.trim_end_matches('/'),
                        object_id
                    ),
                    content_sha256: canonical_sha256(object),
                });
                entity_key_to_plan.insert(dedupe, index);
                index
            }
        };
        endpoints.insert(
            object_id.to_string(),
            Endpoint {
                index: plan_index,
                entity_type,
                active: true,
            },
        );
    }

    // 先把关系对象自身的身份规划成 evidence 实体（1:1，内容寻址）。
    let evidence_base = entity_plans.len();
    let mut relation_plans: Vec<(usize, usize, RelationType, usize)> = Vec::new();
    for relationship in &relationships {
        let map = relationship.as_object().expect("checked above");
        let relationship_id = map["id"].as_str().expect("checked above");
        let source_ref = map
            .get("source_ref")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let target_ref = map
            .get("target_ref")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let relationship_type = map
            .get("relationship_type")
            .and_then(Value::as_str)
            .unwrap_or_default();

        let (Some(src), Some(dst)) = (endpoints.get(source_ref), endpoints.get(target_ref)) else {
            report.unresolved_endpoints += 1;
            continue;
        };
        if !src.active || !dst.active {
            report.inactive_endpoint_relationships_skipped += 1;
            continue;
        }
        let Some((relation_type, reversed)) =
            stix_relation_type(relationship_type, dst.entity_type)
        else {
            report.unsupported_relationships += 1;
            continue;
        };
        let (from, to) = if reversed {
            (dst.index, src.index)
        } else {
            (src.index, dst.index)
        };
        if from == to {
            report.unsupported_relationships += 1;
            continue;
        }
        let evidence_index = entity_plans.len();
        entity_plans.push(ProjectedEntityPlan {
            entity_type: KnowledgeEntityType::Evidence,
            canonical_key: relationship_id.to_string(),
            source_entity_id: relationship_id.to_string(),
            canonical_uri: format!(
                "{}#{}",
                source.source_uri.trim_end_matches('/'),
                relationship_id
            ),
            content_sha256: canonical_sha256(relationship),
        });
        debug_assert!(evidence_index >= evidence_base);
        relation_plans.push((from, to, relation_type, evidence_index));
    }

    let relation_source = format!("stix2.1:{}:{}", source.source_system, source.source_version);

    let mut conn = pool.get()?;
    let mut tx = conn.transaction()?;

    let insert_entity = tx.prepare(
        "INSERT INTO knowledge_entity_refs (entity_ref_id, entity_type, canonical_key)
         VALUES ($1,$2,$3) ON CONFLICT (entity_type,canonical_key) DO NOTHING
         RETURNING entity_ref_id",
    )?;
    let select_entity = tx.prepare(
        "SELECT entity_ref_id FROM knowledge_entity_refs
         WHERE entity_type=$1 AND canonical_key=$2",
    )?;
    let insert_source = tx.prepare(
        "INSERT INTO knowledge_entity_sources (
             source_ref_id, entity_ref_id, source_system, source_entity_id,
             source_version, canonical_uri, source_commit, content_sha256
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
         ON CONFLICT (entity_ref_id,source_system,source_entity_id,source_version) DO NOTHING
         RETURNING source_ref_id",
    )?;
    let select_source = tx.prepare(
        "SELECT source_ref_id, canonical_uri, source_commit, content_sha256
         FROM knowledge_entity_sources
         WHERE entity_ref_id=$1 AND source_system=$2 AND source_entity_id=$3 AND source_version=$4",
    )?;
    let insert_assessment = tx.prepare(
        "INSERT INTO knowledge_entity_source_assessments (source_ref_id)
         VALUES ($1) ON CONFLICT (source_ref_id) DO NOTHING",
    )?;

    let mut entity_refs: Vec<(String, String)> = Vec::with_capacity(entity_plans.len());
    for plan in &entity_plans {
        let entity_type = plan.entity_type.as_str();
        let proposed_entity_ref_id = new_entity_id("ker-");
        let entity_ref_id: String = match tx.query_opt(
            &insert_entity,
            &[&proposed_entity_ref_id, &entity_type, &plan.canonical_key],
        )? {
            Some(row) => row.get(0),
            None => tx
                .query_one(&select_entity, &[&entity_type, &plan.canonical_key])?
                .get(0),
        };

        let proposed_source_ref_id = new_entity_id("kesrc-");
        let source_ref_id: String = match tx.query_opt(
            &insert_source,
            &[
                &proposed_source_ref_id,
                &entity_ref_id,
                &source.source_system,
                &plan.source_entity_id,
                &source.source_version,
                &plan.canonical_uri,
                &source.source_commit,
                &plan.content_sha256,
            ],
        )? {
            Some(row) => row.get(0),
            None => {
                let row = tx.query_one(
                    &select_source,
                    &[
                        &entity_ref_id,
                        &source.source_system,
                        &plan.source_entity_id,
                        &source.source_version,
                    ],
                )?;
                if row.get::<_, Option<String>>(1).as_deref() != Some(plan.canonical_uri.as_str())
                    || row.get::<_, Option<String>>(2).as_deref()
                        != Some(source.source_commit.as_str())
                    || row.get::<_, Option<String>>(3).as_deref()
                        != Some(plan.content_sha256.as_str())
                {
                    return Err(IntelError::Invalid(
                        "source snapshot identity is immutable; use a new source_version for changed metadata"
                            .to_string(),
                    ));
                }
                row.get(0)
            }
        };
        tx.execute(&insert_assessment, &[&source_ref_id])?;
        entity_refs.push((entity_ref_id, source_ref_id));
    }
    report.mapped_entities = entity_plans
        .iter()
        .filter(|plan| plan.entity_type != KnowledgeEntityType::Evidence)
        .count() as u64;

    let insert_relation = tx.prepare(
        "INSERT INTO knowledge_relations (
             relation_id, src_id, dst_id, relation_type, relation_evidence,
             relation_source, confidence, review_status, valid_from, valid_to
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,'CANDIDATE',$8,$9)
         ON CONFLICT (src_id,dst_id,relation_type) DO NOTHING
         RETURNING relation_id",
    )?;
    let select_relation = tx.prepare(
        "SELECT relation_id, review_status FROM knowledge_relations
         WHERE src_id=$1 AND dst_id=$2 AND relation_type=$3",
    )?;
    let insert_evidence = tx.prepare(
        "INSERT INTO knowledge_relation_evidence (
             relation_id, evidence_entity_ref_id, evidence_source_ref_id, evidence_role
         ) VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING",
    )?;

    for (from, to, relation_type, evidence_index) in &relation_plans {
        let (src_ref_id, _) = &entity_refs[*from];
        let (dst_ref_id, _) = &entity_refs[*to];
        let (evidence_ref_id, evidence_source_ref_id) = &entity_refs[*evidence_index];

        let evidence = serde_json::json!({
            "stix_relationship_id": entity_plans[*evidence_index].canonical_key,
            "bundle_sha256": source.bundle_sha256,
            "license_identifier": source.license_identifier,
            "attribution_text": source.attribution_text,
            "projection": "rip.stix2.1.metadata_only",
        });
        let proposed_relation_id = new_entity_id("krel-");
        let created: Option<String> = tx
            .query_opt(
                &insert_relation,
                &[
                    &proposed_relation_id,
                    src_ref_id,
                    dst_ref_id,
                    &relation_type.as_str(),
                    &evidence,
                    &relation_source,
                    &0.5_f32,
                    &Option::<SystemTime>::None,
                    &Option::<SystemTime>::None,
                ],
            )?
            .map(|row| row.get(0));

        let relation_id: String = match created {
            Some(relation_id) => {
                report.candidate_relations_created += 1;
                relation_id
            }
            None => {
                let row = tx.query_one(
                    &select_relation,
                    &[src_ref_id, dst_ref_id, &relation_type.as_str()],
                )?;
                let review_status: String = row.get(1);
                if review_status == "CANDIDATE" {
                    report.candidate_relations_reused += 1;
                } else {
                    report.reviewed_relations_skipped += 1;
                }
                row.get(0)
            }
        };
        let linked = tx.execute(
            &insert_evidence,
            &[
                &relation_id,
                evidence_ref_id,
                evidence_source_ref_id,
                &RelationEvidenceRole::Supports.as_str(),
            ],
        )?;
        if linked == 1 {
            report.evidence_links_created += 1;
        }
    }

    tx.commit()?;
    Ok(report)
}

/// 导出面：把**已批准**的图谱切片装配成 STIX 2.1 对象数组。
///
/// 与投影严格互为逆运算，但不是同一次调用的逆：
///
/// - 只导出 `review_status = 'APPROVED'` 的关系。CANDIDATE 一律不导出——投影
///   写进来的是候选，候选未被人审过，把它当成"图谱的现状"导出等于把审查队列
///   洗成事实。
/// - 对象 id 用 `knowledge_entity_sources.source_entity_id`，即投影时保留的原始
///   STIX id。若来源不是 STIX（例如人工建的实体），该值是本地 id，无法逆推，
///   这类实体计入 `entities_without_stix_identity` 而不是伪造一个 id。
/// - 关系类型按 `stix_relation_type` 的 `reversed` 标记反向还原：投影时
///   `mitigates` 被写成 `MITIGATED_BY` 且端点反转，导出时必须再反转回
///   `mitigates`，否则往返语义会漂移。
/// - 正文一律不导出。库是 metadata_only（`storage_scope` 已由权利记录钉定为
///   `metadata_only`），`description` 从未入库，因此导出的对象只带 `name`、
///   `external_references` 与 `created/modified`。这是**信息不足**，不是丢失：
///   要完整正文就得有 full_text 权利。
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct StixExportReport {
    pub entities: u64,
    pub relationships: u64,
    /// 有实体但缺 STIX id 来源（人工实体/非 STIX 来源），无法出现在导出里。
    pub entities_without_stix_identity: u64,
    /// 缺少可逆关系类型（本地新增的 USES_TOOL 等没有 STIX 对应）而跳过的关系。
    pub relationships_without_stix_type: u64,
    /// 端点被过滤掉（例如对端不 APPROVED 或不在切片内）而跳过的关系。
    pub relationships_with_detached_endpoints: u64,
}

/// 把某来源的 APPROVED 图谱切片导出成 STIX 2.1 对象列表。
///
/// `source_system` 为空表示跨全部来源。返回的对象已按 `(type, id)` 排序，
/// 便于调用方做确定性摘要；调用方负责把它交给 `rip.knowledge.stix.interop`
/// 的 export 分支做真正的 STIX 2.1 合规校验（本函数只做语义装配，不做规范
/// 校验——两件事分开才能让"我组装的形状对不对"与"它是不是合法 STIX"各自
/// 有独立的失败信号）。
pub fn export_approved_stix_objects(
    pool: &PgPool,
    source_system: Option<&str>,
    limit: u32,
) -> IntelResult<(Vec<Value>, StixExportReport)> {
    if limit == 0 || limit > STIX_MAX_OBJECTS as u32 {
        return Err(IntelError::Invalid(format!(
            "STIX export accepts 1..={STIX_MAX_OBJECTS} relations, received {limit}"
        )));
    }
    let mut conn = pool.get()?;

    // 端点实体：只取在**已批准关系**里出现过的端点，避免把整个图谱拖出来。
    let entity_rows = conn.query(
        "SELECT DISTINCT e.entity_ref_id, e.entity_type, e.canonical_key,
                s.source_entity_id, s.canonical_uri, s.source_system,
                s.source_commit, s.content_sha256
         FROM knowledge_entity_refs e
         JOIN knowledge_entity_sources s ON s.entity_ref_id = e.entity_ref_id
         JOIN (
             SELECT src_id AS id FROM knowledge_relations WHERE review_status='APPROVED'
             UNION
             SELECT dst_id AS id FROM knowledge_relations WHERE review_status='APPROVED'
         ) touched ON touched.id = e.entity_ref_id
         WHERE ($1::text IS NULL OR s.source_system = $1)
         ORDER BY e.entity_type, e.canonical_key",
        &[&source_system],
    )?;

    let mut report = StixExportReport::default();
    let mut objects: Vec<Value> = Vec::new();
    // entity_ref_id -> STIX id，仅对能逆推的回填。
    let mut stix_id_of: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    for row in &entity_rows {
        report.entities += 1;
        let entity_ref_id: String = row.get(0);
        let entity_type: String = row.get(1);
        let canonical_key: String = row.get(2);
        let source_entity_id: String = row.get(3);
        let canonical_uri: Option<String> = row.get(4);
        let _source_system: String = row.get(5);
        let source_commit: Option<String> = row.get(6);
        let content_sha256: Option<String> = row.get(7);

        let Some(stix_type) = stix_entity_type_for_export(&entity_type) else {
            report.entities_without_stix_identity += 1;
            continue;
        };
        // 原始 STIX id 形如 `attack-pattern--<uuid>`；不匹配说明这行不是从 STIX
        // 来的，宁可少导一个也不凭空造 id。
        if !source_entity_id.starts_with(&format!("{stix_type}--")) {
            report.entities_without_stix_identity += 1;
            continue;
        }

        let mut object = serde_json::Map::new();
        object.insert("type".into(), Value::String(stix_type.to_string()));
        object.insert("id".into(), Value::String(source_entity_id.clone()));
        object.insert("spec_version".into(), Value::String("2.1".into()));
        // name 用 canonical_key（ATT&CK id / CVE id），因为库内没有标题正文；
        // 读者据此能回查原始来源。
        object.insert("name".into(), Value::String(canonical_key.clone()));
        object.insert(
            "external_references".into(),
            Value::Array(vec![stix_external_reference(stix_type, &canonical_key)]),
        );
        if let Some(commit) = source_commit.as_deref() {
            object.insert(
                "x_rip_source_commit".into(),
                Value::String(commit.to_string()),
            );
        }
        if let Some(sha) = content_sha256.as_deref() {
            object.insert("x_rip_source_sha256".into(), Value::String(sha.to_string()));
        }
        if let Some(uri) = canonical_uri.as_deref() {
            object.insert("x_rip_source_uri".into(), Value::String(uri.to_string()));
        }
        stix_id_of.insert(entity_ref_id, source_entity_id);
        objects.push(Value::Object(object));
    }

    let relation_rows = conn.query(
        "SELECT r.relation_id, r.src_id, r.dst_id, r.relation_type, r.confidence,
                r.relation_evidence
         FROM knowledge_relations r
         WHERE r.review_status = 'APPROVED'
           AND ($1::text IS NULL OR r.relation_source LIKE 'stix2.1:' || $1 || ':%')
         ORDER BY r.relation_id
         LIMIT $2",
        &[&source_system, &(limit as i64)],
    )?;

    for row in &relation_rows {
        let src_id: String = row.get(1);
        let dst_id: String = row.get(2);
        let relation_type: String = row.get(3);
        let confidence: Option<f32> = row.get(4);
        let evidence: Value = row.get(5);

        // 三种丢弃理由分别计数：类型不可逆、端点缺席、两者都缺。
        // 混成一个数字会让读者无法判断该补映射还是该补审核。
        let stix_mapping = stix_relation_type_for_export(&relation_type);
        let (src_stix, dst_stix) = (stix_id_of.get(&src_id), stix_id_of.get(&dst_id));
        let (Some(stix_mapping), Some(src_stix), Some(dst_stix)) =
            (stix_mapping, src_stix, dst_stix)
        else {
            match (stix_mapping, src_stix.is_some() && dst_stix.is_some()) {
                (_, false) => report.relationships_with_detached_endpoints += 1,
                (None, true) => report.relationships_without_stix_type += 1,
                // 类型可逆且两端都在：不可能走到这里。
                (Some(_), true) => unreachable!("checked above"),
            }
            continue;
        };
        let (stix_type, reversed) = stix_mapping;

        // 还原方向：投影时被反转过的类型，导出时再转回来。
        let (source_ref, target_ref) = if reversed {
            (dst_stix.clone(), src_stix.clone())
        } else {
            (src_stix.clone(), dst_stix.clone())
        };

        let mut object = serde_json::Map::new();
        // 关系 id 也必须稳定：投影时原始 relationship id 存在 Evidence 的
        // stix_relationship_id 里，有就用它，没有才用本地 id 派生的确定性 id。
        let stix_relationship_id = evidence
            .get("stix_relationship_id")
            .and_then(Value::as_str)
            .filter(|value| value.starts_with("relationship--"))
            .map(str::to_string)
            .unwrap_or_else(|| {
                // 派生 id 必须可重算：同一 (src,dst,type) 永远同一 id。
                let digest = canonical_sha256(&serde_json::json!({
                    "src": source_ref, "dst": target_ref, "type": stix_type
                }));
                format!("relationship--{}", &digest[..32])
            });
        object.insert("type".into(), Value::String("relationship".into()));
        object.insert("id".into(), Value::String(stix_relationship_id));
        object.insert("spec_version".into(), Value::String("2.1".into()));
        object.insert(
            "relationship_type".into(),
            Value::String(stix_type.to_string()),
        );
        object.insert("source_ref".into(), Value::String(source_ref));
        object.insert("target_ref".into(), Value::String(target_ref));
        if let Some(value) = confidence {
            // STIX confidence 是 0..100 整数；RIP 是 0..1 浮点。
            let scaled = (value as f64 * 100.0).round();
            object.insert(
                "confidence".into(),
                Value::Number(serde_json::Number::from(scaled.clamp(0.0, 100.0) as u64)),
            );
        }
        report.relationships += 1;
        objects.push(Value::Object(object));
    }

    objects.sort_by_key(|object| {
        (
            object
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            object
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        )
    });
    Ok((objects, report))
}

/// RIP 实体类型 → STIX 对象类型（投影映射的逆）。只有确实能逆推的类型才返回。
fn stix_entity_type_for_export(entity_type: &str) -> Option<&'static str> {
    match entity_type {
        "attack_pattern" => Some("attack-pattern"),
        "vulnerability" => Some("vulnerability"),
        "malware" => Some("malware"),
        "security_tool" => Some("tool"),
        "threat_actor" => Some("intrusion-set"),
        "indicator" => Some("indicator"),
        "course_of_action" => Some("course-of-action"),
        "campaign" => Some("campaign"),
        "detection_strategy" => Some("x-mitre-detection-strategy"),
        _ => None,
    }
}

/// RIP 关系类型 → (STIX `relationship_type`, 是否需要反转端点)。
///
/// 这是 `stix_relation_type` 的严格逆。注意 `USES` 与 `USES_TOOL` 都逆到
/// `uses`——投影时按目标类型分叉，导出时目标类型已在对象里，STIX 只认一个
/// `uses`，所以两路都回到同一个值。
fn stix_relation_type_for_export(relation_type: &str) -> Option<(&'static str, bool)> {
    match relation_type {
        "EXPLOITS" => Some(("exploits", false)),
        "DETECTS" => Some(("detects", false)),
        "MITIGATED_BY" => Some(("mitigates", true)),
        "AFFECTS" => Some(("targets", false)),
        "RELATED_TO" => Some(("related-to", false)),
        "SUBTECHNIQUE_OF" => Some(("subtechnique-of", false)),
        "FIXES" => Some(("remediates", false)),
        "REFERENCES" => Some(("attributed-to", false)),
        "SAME_CONTENT" => Some(("duplicate-of", false)),
        "SUPERSEDES" => Some(("revoked-by", true)),
        "USES" | "USES_TOOL" => Some(("uses", false)),
        _ => None,
    }
}

/// 外部引用：把 canonical_key 变成 `external_references[0]`。
///
/// `source_name` 必须按 STIX 惯例填，否则消费方（OpenCTI、ATT&CK Navigator）
/// 认不出这是哪个知识库的 id。
fn stix_external_reference(stix_type: &str, canonical_key: &str) -> Value {
    // ATT&CK 的外部 id 前缀按对象类型区分：T=技术（含 Txxxx.yyy 子技术）、
    // G=组织、M=缓解、S=工具、C=战役。其余来源各自有自己的命名空间。
    let attack_prefix = match stix_type {
        "attack-pattern" => canonical_key.starts_with('T'),
        "intrusion-set" => canonical_key.starts_with('G'),
        "course-of-action" => canonical_key.starts_with('M'),
        "tool" => canonical_key.starts_with('S'),
        "campaign" => canonical_key.starts_with('C'),
        // 检测策略等 ATT&CK 扩展对象用 DET 前缀，同样来自 ATT&CK。
        "x-mitre-detection-strategy" => canonical_key.starts_with("DET"),
        _ => false,
    };
    let source_name = if attack_prefix {
        "mitre-attack"
    } else if canonical_key.starts_with("CVE-") {
        "cve"
    } else if canonical_key.starts_with("CAPEC-") {
        "capec"
    } else {
        "rip-knowledge-graph"
    };
    let url = match source_name {
        "mitre-attack" => format!("https://attack.mitre.org/{}", canonical_key),
        "cve" => format!("https://www.cve.org/CVERecord?id={canonical_key}"),
        "capec" => format!(
            "https://capec.mitre.org/data/definitions/{}.html",
            &canonical_key[6..]
        ),
        _ => String::new(),
    };
    let mut reference = serde_json::Map::new();
    reference.insert("source_name".into(), Value::String(source_name.to_string()));
    reference.insert(
        "external_id".into(),
        Value::String(canonical_key.to_string()),
    );
    if !url.is_empty() {
        reference.insert("url".into(), Value::String(url));
    }
    Value::Object(reference)
}
