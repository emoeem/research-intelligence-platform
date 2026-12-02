//! Evaluator（评估）确定性实现。
//!
//! # 能评估什么、不能评估什么（这条边界是本模块的核心）
//!
//! 六项**结构性**检查全部由请求载荷确定性算出，不读外部数据面、不看当前时钟：
//!
//! - `completeness`：被评对象 ID 与证据集都非空即 100，否则 0；
//! - `evidence_coverage`：被引证据 `citation_refs ∩ evidence_refs` 占
//!   `evidence_refs` 的比例（未声明 `citation_refs` 视为「无主张面」给 100）；
//!   未用到的证据即覆盖不足；
//! - `citation_integrity`：`citation_refs` 全部落在 `evidence_refs` 内的比例；
//!   未声明给 100（无主张即无悬空引文），声明了空清单给 0；
//! - `provenance_coverage`：ID 带本族规范前缀（`syn-`/`cite-`/`plan-`）即 100，否则 40；
//! - `consistency`：ID 不超过 64 字符即 100，否则 60；
//! - `freshness`：只校验**策略声明**完备性 —— 给了 `freshness_policy`
//!   （`as_of` + `max_age_days`）即 100，否则 0。
//!
//! 三项**完整质量维度**当前一律计入 `unassessed_dimensions`，因为它们需要
//! 本能力拿不到的权威面：
//!
//! - `accuracy`：需要 claim 级独立 ground truth，不能用「引文存在」当「内容为真」；
//! - `source_quality`：需要版本化的源质量评估，并入 Evidence 才可读；
//! - `reproducibility`：只有请求携带可复现 Manifest 且三层（审计重建/执行重放/
//!   结果比对）全部 `COMPLETE` 时才算已评估，否则仍未评估。
//!
//! 因此：**默认判定恒为 `INCOMPLETE`**。这不是缺陷，是诚实状态 ——
//! `overall_score` 只是已执行结构检查的均值，不能单独当作质量结论。
//! 详见 `docs/rip3/EVALUATOR-QUALITY-GAP-REPORT-2026-12-01.md`。
//!
//! 同样诚实的一条：`freshness` 检查当前**不比对真实证据时间戳**，因为没有证据
//! 时间面进入请求载荷；它只证明「本 run 声明了自己的时效口径」。真实时间比对
//! 随 `source_quality`/`accuracy` 一起留给权威来源接入。

use crate::capabilities::CapabilityExec;
use crate::contract::{CapabilityFailure, CapabilityId, Correlation, ProvenanceAnchor};
use crate::reproducibility::{assess_manifest, ReproducibilityAssessment, ResearchRunManifest};
use serde::{Deserialize, Serialize};

/// 被评对象族。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubjectKind {
    /// 综合成果（syn- 前缀）。
    Synthesis,
    /// 引文清单（cite- 前缀）。
    Citation,
    /// 研究计划（plan- 前缀）。
    Plan,
}

impl SubjectKind {
    /// 对应产出面的规范前缀。
    pub fn canonical_prefix(&self) -> &'static str {
        match self {
            SubjectKind::Synthesis => "syn-",
            SubjectKind::Citation => "cite-",
            SubjectKind::Plan => "plan-",
        }
    }

    /// 词表字符串（summary 文案用）。
    pub fn as_str(&self) -> &'static str {
        match self {
            SubjectKind::Synthesis => "synthesis",
            SubjectKind::Citation => "citation",
            SubjectKind::Plan => "plan",
        }
    }
}

/// 被评对象引用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubjectRef {
    /// 对象族。
    pub kind: SubjectKind,
    /// 对象 ID（非空）。
    pub id: String,
}

/// 检查项词表（六项结构检查）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvaluatorCheck {
    /// 完整性：对象与证据集非空。
    Completeness,
    /// 证据覆盖：证据集被主张面用到的比例。
    EvidenceCoverage,
    /// 引文锚完整性：引文全部可解析。
    CitationIntegrity,
    /// 锚覆盖率：ID 带本族规范前缀。
    ProvenanceCoverage,
    /// 一致性：ID 形状稳定。
    Consistency,
    /// 时效：时效策略声明完备。
    Freshness,
}

impl EvaluatorCheck {
    /// 词表字符串。
    pub fn as_str(&self) -> &'static str {
        match self {
            EvaluatorCheck::Completeness => "completeness",
            EvaluatorCheck::EvidenceCoverage => "evidence_coverage",
            EvaluatorCheck::CitationIntegrity => "citation_integrity",
            EvaluatorCheck::ProvenanceCoverage => "provenance_coverage",
            EvaluatorCheck::Consistency => "consistency",
            EvaluatorCheck::Freshness => "freshness",
        }
    }
}

/// 时效策略：固定评估时点，避免「当前时间」让评分不可复现。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FreshnessPolicy {
    /// 评估时点（固定值，RFC 3339 date-time）。
    pub as_of: String,
    /// 允许的最大证据年龄（天）。
    pub max_age_days: u32,
}

/// 完整质量维度（当前拿不到权威来源，故未评估）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnassessedDimension {
    /// 内容准确性：需要 claim 级独立 ground truth。
    Accuracy,
    /// 源质量：需要版本化的源质量评估。
    SourceQuality,
    /// 可复现性：需要三层齐全的可复现 Manifest。
    Reproducibility,
}

impl UnassessedDimension {
    /// 词表字符串。
    pub fn as_str(&self) -> &'static str {
        match self {
            UnassessedDimension::Accuracy => "accuracy",
            UnassessedDimension::SourceQuality => "source_quality",
            UnassessedDimension::Reproducibility => "reproducibility",
        }
    }
}

/// evaluator 输入载荷。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluatorInput {
    /// 被评对象。
    pub subject: SubjectRef,
    /// 只读 Evidence 数据面的证据 ID（1..=100，互异）。
    pub evidence_refs: Vec<String>,
    /// 被评成果中出现的证据引文（可选，互异）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation_refs: Option<Vec<String>>,
    /// 时效策略（选择 freshness 检查时必填）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freshness_policy: Option<FreshnessPolicy>,
    /// 检查项（1 到 6 项，互异）。
    pub checks: Vec<EvaluatorCheck>,
    /// Versioned Research Run Manifest（可选）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reproducibility_manifest: Option<ResearchRunManifest>,
}

/// 单项得分。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckScore {
    /// 检查项。
    pub check: EvaluatorCheck,
    /// 得分（0 到 100）。
    pub score: u8,
    /// 是否过线（阈值 60）。
    pub passed: bool,
}

/// 评估判定词表。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum EvaluatorVerdict {
    /// 通过：所有完整质量维度都已评估，且 overall_score 不低于 60。
    Pass,
    /// 转人工复核：所有维度已评估但 overall_score 低于 60。
    Review,
    /// 未完成：至少一个完整质量维度未评估（默认态）。
    Incomplete,
}

impl EvaluatorVerdict {
    /// 词表字符串。
    pub fn as_str(&self) -> &'static str {
        match self {
            EvaluatorVerdict::Pass => "PASS",
            EvaluatorVerdict::Review => "REVIEW",
            EvaluatorVerdict::Incomplete => "INCOMPLETE",
        }
    }
}

/// evaluator 输出载荷。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvaluatorOutput {
    /// 被评对象（原样回传）。
    pub subject: SubjectRef,
    /// 各检查项得分（与 checks 等长同序）。
    pub scores: Vec<CheckScore>,
    /// 已执行检查项的均值（向下取整；未评估维度不计分）。
    pub overall_score: u8,
    /// 未评估的完整质量维度（非空时 verdict 必为 INCOMPLETE）。
    pub unassessed_dimensions: Vec<UnassessedDimension>,
    /// 判定。
    pub verdict: EvaluatorVerdict,
    /// 可复现性评估（仅当请求携带 Manifest 时给出；只证明元数据完备，
    /// 不声称执行过重放）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reproducibility_assessment: Option<ReproducibilityAssessment>,
}

/// evaluator 能力标记类型。
pub struct EvaluatorCapability;

/// 过线阈值（与既有 mock 口径一致）。
const PASS_THRESHOLD: u8 = 60;

fn score_of(raw: u64) -> u8 {
    raw.min(100) as u8
}

impl CapabilityExec for EvaluatorCapability {
    type Input = EvaluatorInput;
    type Output = EvaluatorOutput;
    const ID: CapabilityId = CapabilityId::Evaluator;

    fn run(
        _correlation: &Correlation,
        input: Self::Input,
    ) -> Result<(Self::Output, String, Vec<ProvenanceAnchor>), CapabilityFailure> {
        if input.checks.is_empty() {
            return Err(CapabilityFailure::validation(
                "CAP-EVALUATOR-NO-CHECKS",
                "checks 不得为空",
            ));
        }
        if input.subject.id.trim().is_empty() {
            return Err(CapabilityFailure::validation(
                "CAP-EVALUATOR-SUBJECT-EMPTY",
                "subject.id 不得为空白文本",
            ));
        }
        if input.evidence_refs.is_empty() {
            return Err(CapabilityFailure::validation(
                "CAP-EVALUATOR-NO-EVIDENCE",
                "evidence_refs 不得为空（无证据不评估）",
            ));
        }
        if input.evidence_refs.iter().any(|id| id.trim().is_empty()) {
            return Err(CapabilityFailure::validation(
                "CAP-EVALUATOR-EVIDENCE-EMPTY-ID",
                "evidence_refs 含空白 ID",
            ));
        }
        if let Some(citation_refs) = &input.citation_refs {
            if citation_refs.iter().any(|id| id.trim().is_empty()) {
                return Err(CapabilityFailure::validation(
                    "CAP-EVALUATOR-CITATION-EMPTY-ID",
                    "citation_refs 含空白 ID",
                ));
            }
        }
        // 互异校验（Schema uniqueItems 同口径的 typed 层兜底）。
        let mut seen = std::collections::HashSet::new();
        for check in &input.checks {
            if !seen.insert(std::mem::discriminant(check)) {
                return Err(CapabilityFailure::validation(
                    "CAP-EVALUATOR-CHECK-DUPLICATE",
                    "checks 含重复检查项",
                ));
            }
        }
        let evidence_set: std::collections::HashSet<&str> =
            input.evidence_refs.iter().map(String::as_str).collect();
        if evidence_set.len() != input.evidence_refs.len() {
            return Err(CapabilityFailure::validation(
                "CAP-EVALUATOR-EVIDENCE-DUPLICATE",
                "evidence_refs 含重复 ID",
            ));
        }
        if input.checks.contains(&EvaluatorCheck::Freshness) && input.freshness_policy.is_none() {
            // Schema 的 allOf 条件已拦；这里是 typed 直调路径的兜底。
            return Err(CapabilityFailure::validation(
                "CAP-EVALUATOR-FRESHNESS-POLICY-MISSING",
                "选择 freshness 检查时必须提供 freshness_policy",
            ));
        }
        if input.checks.contains(&EvaluatorCheck::Freshness) {
            if let Some(policy) = &input.freshness_policy {
                if policy.as_of.trim().is_empty() || policy.max_age_days == 0 {
                    return Err(CapabilityFailure::validation(
                        "CAP-EVALUATOR-FRESHNESS-POLICY-INVALID",
                        "freshness_policy.as_of 不得为空且 max_age_days 必须为正",
                    ));
                }
            }
        }

        // 可复现性：只有 Manifest 存在时才评估 Manifest 完备性。
        let reproducibility_assessment = match &input.reproducibility_manifest {
            Some(manifest) => Some(assess_manifest(manifest).map_err(|error| {
                CapabilityFailure::validation("CAP-EVALUATOR-MANIFEST-INVALID", error)
            })?),
            None => None,
        };

        let prefix = input.subject.kind.canonical_prefix();
        let cited_total = input.citation_refs.as_ref().map(Vec::len);
        let cited_resolved = input.citation_refs.as_ref().map(|refs| {
            refs.iter()
                .filter(|id| evidence_set.contains(id.as_str()))
                .count()
        });

        let scores: Vec<CheckScore> = input
            .checks
            .iter()
            .map(|check| {
                let score: u8 = match check {
                    EvaluatorCheck::Completeness => {
                        if input.subject.id.trim().is_empty() || input.evidence_refs.is_empty() {
                            0
                        } else {
                            100
                        }
                    }
                    // 证据覆盖 = 证据集里真正被主张面用到的比例。
                    // 未声明 citation_refs 视为无主张面，不以「没用到」扣分。
                    EvaluatorCheck::EvidenceCoverage => match cited_resolved {
                        None => 100,
                        Some(resolved) => {
                            score_of((resolved as u64) * 100 / (input.evidence_refs.len() as u64))
                        }
                    },
                    // 引文锚完整性 = 引文全部可解析的比例。
                    EvaluatorCheck::CitationIntegrity => match (cited_resolved, cited_total) {
                        (None, _) => 100,
                        (Some(_), Some(0)) => 0,
                        (Some(resolved), Some(total)) => {
                            score_of((resolved as u64) * 100 / (total as u64))
                        }
                        (Some(resolved), None) => {
                            score_of((resolved as u64) * 100 / (input.evidence_refs.len() as u64))
                        }
                    },
                    EvaluatorCheck::ProvenanceCoverage => {
                        if input.subject.id.starts_with(prefix) {
                            100
                        } else {
                            40
                        }
                    }
                    EvaluatorCheck::Consistency => {
                        if input.subject.id.chars().count() <= 64 {
                            100
                        } else {
                            60
                        }
                    }
                    // 只证明时效策略已声明，不比对真实证据时间戳（见模块文档）。
                    EvaluatorCheck::Freshness => match &input.freshness_policy {
                        Some(policy)
                            if !policy.as_of.trim().is_empty() && policy.max_age_days > 0 =>
                        {
                            100
                        }
                        _ => 0,
                    },
                };
                CheckScore {
                    check: *check,
                    score,
                    passed: score >= PASS_THRESHOLD,
                }
            })
            .collect();

        let total: u64 = scores.iter().map(|s| s.score as u64).sum();
        let overall = (total / scores.len() as u64) as u8;

        // 三项完整质量维度：accuracy / source_quality 恒未评估（无权威面）；
        // reproducibility 仅在 Manifest 三层全 COMPLETE 时算已评估。
        let mut unassessed = vec![
            UnassessedDimension::Accuracy,
            UnassessedDimension::SourceQuality,
        ];
        let reproducibility_complete = reproducibility_assessment
            .as_ref()
            .is_some_and(ReproducibilityAssessment::is_complete);
        if !reproducibility_complete {
            unassessed.push(UnassessedDimension::Reproducibility);
        }

        let verdict = if !unassessed.is_empty() {
            EvaluatorVerdict::Incomplete
        } else if overall >= PASS_THRESHOLD {
            EvaluatorVerdict::Pass
        } else {
            EvaluatorVerdict::Review
        };

        let check_count = scores.len();
        let unassessed_text = unassessed
            .iter()
            .map(UnassessedDimension::as_str)
            .collect::<Vec<_>>()
            .join("/");
        let summary = format!(
            "评估 {} {}：overall {overall} / verdict {}（结构检查 {check_count} 项；未评估维度 {unassessed_text}）",
            input.subject.kind.as_str(),
            input.subject.id,
            verdict.as_str()
        );
        Ok((
            EvaluatorOutput {
                subject: input.subject,
                scores,
                overall_score: overall,
                unassessed_dimensions: unassessed,
                verdict,
                reproducibility_assessment,
            },
            summary,
            Vec::new(),
        ))
    }
}
