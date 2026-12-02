//! 研究运行 Manifest 的采集、持久化与受控重放面（P5 阻断项闭环）。
//!
//! 背景：`research_engine::reproducibility` 定义了版本化 Manifest 契约与确定性
//! 完备性评估，但那份契约此前只能由调用方把 JSON 塞进 Evaluator 请求体——没有
//! 任何东西采集过一份，也没有任何东西把它存下来。于是「可复现」成了对一个只
//! 存在于某个 HTTP body 里的文档的断言。
//!
//! 本模块补三件事，并且刻意只做这三件：
//!
//! 1. **采集**（[`capture_manifest`]）：从 PG 里能证明的事实推导 Manifest 字段。
//!    数据库不记录的字段（模型身份、prompt bundle、运行时摘要）留给调用方显式
//!    传入；两者都没有的字段就**保持缺失**，由评估把这些字段列进
//!    `missing_fields`。采集器不猜、不补默认值、不把「未知」写成「已知」。
//! 2. **持久化**（[`seal_manifest`]）：以等价序列化后的 SHA-256 为主键落库。
//!    同内容重复封存是幂等的；内容一变就是新行，旧行不被覆盖。
//! 3. **受控重放**（[`plan_replay`] / [`record_replay`]）：把「该重跑什么」算成
//!    一份可执行的计划，把「实际跑了、结果如何」记成一条追加事件。**记录重放
//!    输入不等于执行过重放**——`plan_replay` 明确产出 `NOT_EXECUTED`，只有
//!    [`record_replay`] 落下的行才带真实 outcome 与输出摘要差异。
//!
//! 红线：本模块不批准任何东西、不生成分数、不把缺失字段补成通过状态。

use crate::{new_entity_id, IntelError, IntelResult, PgPool};
use research_engine::reproducibility::{
    assess_manifest, ReproducibilityAssessment, ReproducibilityState, ResearchRunManifest,
    RetrievedDocument,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// 采集时调用方必须显式提供的运行身份面（数据库不记录这些）。
#[derive(Debug, Clone)]
pub struct CaptureIdentity {
    /// 运行标识（稳定，不随重跑改变）。
    pub run_id: String,
    /// 封存时间戳（RFC3339，调用方给，避免采集器自己发明时间）。
    pub captured_at: String,
    /// 执行位置：`host` / `container` / `mixed`。
    pub execution_mode: String,
    /// 研究任务 ID（PG `research_tasks.task_id`）。
    pub task_id: String,
}

/// 调用方可补的模型/工具/运行时身份。全部为 `None` 时采集器如实报告缺失。
#[derive(Debug, Clone, Default)]
pub struct RunEnvironment {
    /// 原始任务输入 SHA-256。
    pub task_input_sha256: Option<String>,
    /// 归一化后任务输入 SHA-256。
    pub normalized_input_sha256: Option<String>,
    /// 研究计划 SHA-256。
    pub research_plan_sha256: Option<String>,
    /// Planner 实现/版本。
    pub planner_version: Option<String>,
    /// Prompt bundle 摘要。
    pub prompt_bundle_sha256: Option<String>,
    /// 模型提供方。
    pub model_provider: Option<String>,
    /// 精确模型标识/版本。
    pub model_id: Option<String>,
    /// 模型参数摘要。
    pub model_parameters_sha256: Option<String>,
    /// 工具清单摘要。
    pub tool_manifest_digest: Option<String>,
    /// 工具 ID → 可执行文件 SHA-256。
    pub tool_binary_digests: BTreeMap<String, String>,
    /// 运行时实现/版本身份。
    pub runtime_digest: Option<String>,
    /// 容器镜像摘要（container/mixed 模式必需）。
    pub container_digest: Option<String>,
    /// 检索索引代次/版本。
    pub retrieval_index_version: Option<String>,
    /// 知识语料快照摘要。
    pub knowledge_snapshot_digest: Option<String>,
    /// 工作流定义版本。
    pub workflow_definition_version: Option<String>,
    /// 执行轨迹 SHA-256。
    pub execution_trace_sha256: Option<String>,
    /// 环境元数据 SHA-256。
    pub environment_metadata_sha256: Option<String>,
    /// 非确定性成分清单。
    pub nondeterministic_components: Vec<String>,
}

/// 从 PG 读出的、可证明的采集事实。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedFacts {
    /// 最终报告摘要（`report_ir` 规范化 JSON 的 SHA-256）。
    pub final_report_sha256: Option<String>,
    /// 报告 ID（用于重放计划定位产物）。
    pub report_id: Option<String>,
    /// Evidence ID → content_hash。
    pub source_evidence_hashes: BTreeMap<String, String>,
    /// 检索快照：由报告 findings 的 evidence_refs 按出现顺序定秩。
    pub retrieved_documents: Vec<RetrievedDocument>,
}

/// 采集结果：Manifest、评估、以及采集器实际用到的 PG 事实。
#[derive(Debug, Clone)]
pub struct CaptureOutcome {
    /// 封存后的 Manifest。
    pub manifest: ResearchRunManifest,
    /// 确定性完备性评估（缺失字段如实列出）。
    pub assessment: ReproducibilityAssessment,
    /// 采集器从数据库证明的事实（供调用方核对来源）。
    pub facts: CapturedFacts,
    /// 本次采集实际用到的执行期钉定（None = 该 run 没有 pin 记录）。
    pub pins: Option<crate::run_pins::RunPins>,
    /// 每个钉定字段的来源：`pin`（执行期记录）/ `argument`（调用方传参）/
    /// `derived`（从数据库现算）/ `absent`（真的没有）。
    pub field_sources: BTreeMap<String, &'static str>,
}

/// 从 PG 读任务报告与 Evidence，采集成一份 Manifest。
///
/// 只读：本函数不写任何表。落库由 [`seal_manifest`] 单独负责。
pub fn capture_manifest(
    pool: &PgPool,
    identity: &CaptureIdentity,
    environment: &RunEnvironment,
) -> IntelResult<CaptureOutcome> {
    validate_identity(identity)?;

    let mut conn = pool.get()?;

    // 报告：取该任务最新一版 report_ir。规范化为紧凑 JSON 后取 SHA-256，
    // 保证「同一份 IR 换个排版仍是同一份摘要」。
    let report_row = conn.query_opt(
        "SELECT report_id, report_ir FROM reports \
         WHERE task_id = $1 ORDER BY created_at DESC, report_id DESC LIMIT 1",
        &[&identity.task_id],
    )?;
    let (report_id, final_report_sha256) = match report_row {
        Some(row) => {
            let id: String = row.get(0);
            let ir: Value = row.get(1);
            let digest =
                sha256_hex(&serde_json::to_vec(&ir).map_err(|error| {
                    IntelError::Invalid(format!("report_ir reserialize: {error}"))
                })?);
            (Some(id), Some(digest))
        }
        None => (None, None),
    };

    // Evidence：报告 findings 里引用的 evidence 实体与 content_hash 对账。
    // 只认 PG 里真实存在且有 64 位小写哈希的行；不存在的引用不补。
    let mut source_evidence_hashes = BTreeMap::new();
    let mut retrieved_documents = Vec::new();
    let evidence_rows = conn.query(
        "SELECT f.evidence_refs FROM findings f WHERE f.task_id = $1 ORDER BY f.finding_id",
        &[&identity.task_id],
    )?;
    let mut rank: u32 = 0;
    let mut seen = std::collections::BTreeSet::new();
    for row in evidence_rows {
        let refs: Value = row.get(0);
        let Some(items) = refs.as_array() else {
            continue;
        };
        for item in items {
            let Some(evidence_id) = evidence_ref_id(item) else {
                continue;
            };
            if !seen.insert(evidence_id.to_string()) {
                continue;
            }
            let Some(hash_row) = conn.query_opt(
                "SELECT content_hash FROM knowledge_evidence_provenance \
                 WHERE evidence_id = $1 ORDER BY captured_at DESC LIMIT 1",
                &[&evidence_id],
            )?
            else {
                continue;
            };
            let content_hash: String = hash_row.get(0);
            if !is_sha256(&content_hash) {
                continue;
            }
            rank += 1;
            source_evidence_hashes.insert(evidence_id.to_string(), content_hash.clone());
            retrieved_documents.push(RetrievedDocument {
                document_id: evidence_id.to_string(),
                rank,
                content_sha256: content_hash,
            });
        }
    }

    let facts = CapturedFacts {
        final_report_sha256: final_report_sha256.clone(),
        report_id,
        source_evidence_hashes: source_evidence_hashes.clone(),
        retrieved_documents: retrieved_documents.clone(),
    };

    // 执行期钉定优先于调用方传参：命令行上写什么都可以，只有 pins 是执行时
    // 落下的。缺 pins 时才退回参数，两者都没有就留空（并进 missing_fields）。
    let pins = crate::run_pins::latest_pins(pool, &identity.run_id)?;
    let derived_snapshot = crate::run_pins::compute_knowledge_snapshot_digest(pool)?;
    let derived_index = crate::run_pins::detect_retrieval_index_version(pool)?;
    let mut field_sources: BTreeMap<String, &'static str> = BTreeMap::new();
    // 三态合一：pin > argument > derived > absent。派生值只在两者皆空时使用，
    // 因为它是「当前语料」而不是「执行时语料」——这一点必须在来源里可见。
    macro_rules! pick {
        ($field:expr, $pin:expr, $arg:expr) => {{
            let chosen = if $pin.is_some() {
                field_sources.insert($field.to_string(), "pin");
                $pin.clone()
            } else if $arg.is_some() {
                field_sources.insert($field.to_string(), "argument");
                $arg.clone()
            } else {
                field_sources.insert($field.to_string(), "absent");
                None
            };
            chosen
        }};
    }
    let pinned = pins.clone().unwrap_or_default();
    let task_input_sha256 = pick!(
        "task_input_sha256",
        pinned.task_input_sha256,
        environment.task_input_sha256
    );
    let normalized_input_sha256 = pick!(
        "normalized_input_sha256",
        pinned.normalized_input_sha256,
        environment.normalized_input_sha256
    );
    let research_plan_sha256 = pick!(
        "research_plan_sha256",
        pinned.research_plan_sha256,
        environment.research_plan_sha256
    );
    let planner_version = pick!(
        "planner_version",
        pinned.planner_version,
        environment.planner_version
    );
    let prompt_bundle_sha256 = pick!(
        "prompt_bundle_sha256",
        pinned.prompt_bundle_sha256,
        environment.prompt_bundle_sha256
    );
    let model_provider = pick!(
        "model_provider",
        pinned.model_provider,
        environment.model_provider
    );
    let model_id = pick!("model_id", pinned.model_id, environment.model_id);
    let model_parameters_sha256 = pick!(
        "model_parameters_sha256",
        pinned.model_parameters_sha256,
        environment.model_parameters_sha256
    );
    let tool_manifest_digest = pick!(
        "tool_manifest_digest",
        pinned.tool_manifest_digest,
        environment.tool_manifest_digest
    );
    let runtime_digest = pick!(
        "runtime_digest",
        pinned.runtime_digest,
        environment.runtime_digest
    );
    let container_digest = pick!(
        "container_digest",
        pinned.container_digest,
        environment.container_digest
    );
    let workflow_definition_version = pick!(
        "workflow_definition_version",
        pinned.workflow_definition_version,
        environment.workflow_definition_version
    );
    let execution_trace_sha256 = pick!(
        "execution_trace_sha256",
        pinned.execution_trace_sha256,
        environment.execution_trace_sha256
    );
    let environment_metadata_sha256 = pick!(
        "environment_metadata_sha256",
        pinned.environment_metadata_sha256,
        environment.environment_metadata_sha256
    );
    // 检索索引与语料快照：pin 优先；否则用现算值，并如实标为 derived。
    let retrieval_index_version = match (
        pinned.retrieval_index_version.clone(),
        environment.retrieval_index_version.clone(),
        derived_index,
    ) {
        (Some(value), _, _) => {
            field_sources.insert("retrieval_index_version".to_string(), "pin");
            Some(value)
        }
        (None, Some(value), _) => {
            field_sources.insert("retrieval_index_version".to_string(), "argument");
            Some(value)
        }
        (None, None, Some(value)) => {
            field_sources.insert("retrieval_index_version".to_string(), "derived");
            Some(value)
        }
        (None, None, None) => {
            field_sources.insert("retrieval_index_version".to_string(), "absent");
            None
        }
    };
    let knowledge_snapshot_digest = match (
        pinned.knowledge_snapshot_digest.clone(),
        environment.knowledge_snapshot_digest.clone(),
    ) {
        (Some(value), _) => {
            field_sources.insert("knowledge_snapshot_digest".to_string(), "pin");
            Some(value)
        }
        (None, Some(value)) => {
            field_sources.insert("knowledge_snapshot_digest".to_string(), "argument");
            Some(value)
        }
        (None, None) => {
            // 语料摘要总能现算出来，但它是「当前语料」不是「执行时语料」，
            // 所以来源标 derived —— 重放时会重新比对，不一致就说明语料漂了。
            field_sources.insert("knowledge_snapshot_digest".to_string(), "derived");
            Some(derived_snapshot.clone())
        }
    };
    let tool_binary_digests = if !pinned.tool_binary_digests.is_empty() {
        field_sources.insert("tool_binary_digests".to_string(), "pin");
        pinned.tool_binary_digests.clone()
    } else if !environment.tool_binary_digests.is_empty() {
        field_sources.insert("tool_binary_digests".to_string(), "argument");
        environment.tool_binary_digests.clone()
    } else {
        field_sources.insert("tool_binary_digests".to_string(), "absent");
        BTreeMap::new()
    };
    let nondeterministic_components = if !pinned.nondeterministic_components.is_empty() {
        pinned.nondeterministic_components.clone()
    } else {
        environment.nondeterministic_components.clone()
    };
    let execution_mode = if pins.is_some() {
        pinned.execution_mode.clone()
    } else {
        identity.execution_mode.clone()
    };

    let manifest = ResearchRunManifest {
        schema_version: "1".to_string(),
        run_id: identity.run_id.clone(),
        captured_at: identity.captured_at.clone(),
        task_input_sha256,
        normalized_input_sha256,
        research_plan_sha256,
        planner_version,
        prompt_bundle_sha256,
        model_provider,
        model_id,
        model_parameters_sha256,
        tool_manifest_digest,
        tool_binary_digests,
        execution_mode,
        runtime_digest,
        container_digest,
        retrieval_index_version,
        knowledge_snapshot_digest,
        retrieved_documents,
        source_evidence_hashes,
        workflow_definition_version,
        execution_trace_sha256,
        environment_metadata_sha256,
        final_report_sha256,
        nondeterministic_components,
    };

    let assessment = assess_manifest(&manifest)
        .map_err(|error| IntelError::Invalid(format!("manifest assessment: {error}")))?;

    Ok(CaptureOutcome {
        manifest,
        assessment,
        facts,
        pins,
        field_sources,
    })
}

/// 封存结果：新写入或已存在的行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedManifest {
    /// 规范序列化后的 SHA-256（主键）。
    pub manifest_sha256: String,
    /// 本次是否真的插入了新行（false = 同内容已封存，幂等命中）。
    pub inserted: bool,
    /// 评估结论（与新行/既有行一致，因为主键由内容决定）。
    pub assessment: ReproducibilityAssessment,
}

/// 把 Manifest 落库。以等价序列化 SHA-256 为主键，同内容幂等。
pub fn seal_manifest(pool: &PgPool, manifest: &ResearchRunManifest) -> IntelResult<SealedManifest> {
    let assessment = assess_manifest(manifest)
        .map_err(|error| IntelError::Invalid(format!("manifest assessment: {error}")))?;
    let body = serde_json::to_value(manifest)
        .map_err(|error| IntelError::Invalid(format!("manifest serialize: {error}")))?;

    let mut conn = pool.get()?;
    let missing = serde_json::to_value(&assessment.missing_fields)
        .map_err(|error| IntelError::Invalid(format!("missing_fields serialize: {error}")))?;

    let inserted = conn.query_opt(
        "INSERT INTO research_run_manifests (\
             manifest_sha256, run_id, schema_version, captured_at, execution_mode, \
             manifest_body, audit_reconstruction, execution_replay, result_comparison, \
             missing_fields, contains_nondeterminism, replay_note\
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) \
         ON CONFLICT (manifest_sha256) DO NOTHING \
         RETURNING manifest_sha256",
        &[
            &assessment.manifest_sha256,
            &manifest.run_id,
            &manifest.schema_version,
            &manifest.captured_at,
            &manifest.execution_mode,
            &body,
            &state_str(assessment.audit_reconstruction),
            &state_str(assessment.execution_replay),
            &state_str(assessment.result_comparison),
            &missing,
            &assessment.contains_nondeterminism,
            &assessment.replay_note,
        ],
    )?;

    Ok(SealedManifest {
        manifest_sha256: assessment.manifest_sha256.clone(),
        inserted: inserted.is_some(),
        assessment,
    })
}

/// 读回一份已封存的 Manifest（返回库内原始 body 与记录时评估）。
pub fn load_manifest(pool: &PgPool, manifest_sha256: &str) -> IntelResult<Option<StoredManifest>> {
    if !is_sha256(manifest_sha256) {
        return Err(IntelError::Invalid(
            "manifest_sha256 must be 64 lowercase hex characters".to_string(),
        ));
    }
    let mut conn = pool.get()?;
    let row = conn.query_opt(
        "SELECT manifest_body, audit_reconstruction, execution_replay, result_comparison, \
                missing_fields, contains_nondeterminism, replay_note, recorded_at::text \
         FROM research_run_manifests WHERE manifest_sha256 = $1",
        &[&manifest_sha256],
    )?;
    let Some(row) = row else { return Ok(None) };
    let body: Value = row.get(0);
    let missing: Value = row.get(4);
    Ok(Some(StoredManifest {
        manifest_sha256: manifest_sha256.to_string(),
        body,
        audit_reconstruction: row.get(1),
        execution_replay: row.get(2),
        result_comparison: row.get(3),
        missing_fields: missing
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        contains_nondeterminism: row.get(5),
        replay_note: row.get(6),
        recorded_at: row.get(7),
    }))
}

/// 库内已封存 Manifest 的读回形状（body 保持封存时的字节语义）。
#[derive(Debug, Clone)]
pub struct StoredManifest {
    /// 主键摘要。
    pub manifest_sha256: String,
    /// 封存时的 Manifest JSON。
    pub body: Value,
    /// 记录时的审计重建状态。
    pub audit_reconstruction: String,
    /// 记录时的执行重放状态。
    pub execution_replay: String,
    /// 记录时的结果比对状态。
    pub result_comparison: String,
    /// 记录时的缺失字段。
    pub missing_fields: Vec<String>,
    /// 记录时是否含非确定性成分。
    pub contains_nondeterminism: bool,
    /// 记录时的重放说明。
    pub replay_note: String,
    /// 入库时间（库侧文本）。
    pub recorded_at: String,
}

/// 重放计划：该重跑什么、缺什么、以及**明确没有执行**。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayPlan {
    /// 目标 Manifest 摘要。
    pub manifest_sha256: String,
    /// `audit-only`（只能重建）/ `blocked`（缺输入不能重放）/ `replayable`。
    pub readiness: String,
    /// 必须重跑的工具（ID → 二进制摘要）。
    pub tools_to_reinvoke: BTreeMap<String, String>,
    /// 需要复核的检索快照。
    pub documents_to_refetch: Vec<RetrievedDocument>,
    /// 需要重新对账的 Evidence。
    pub evidence_to_recheck: Vec<String>,
    /// 阻塞重放的缺失字段。
    pub blocking_fields: Vec<String>,
    /// 恒为 `NOT_EXECUTED`：计划不等于重放。
    pub execution_state: String,
    /// 输出比对的基线摘要（有 final_report_sha256 才有）。
    pub baseline_output_sha256: Option<String>,
    /// 说明。
    pub note: String,
}

/// 依据已封存 Manifest 生成重放计划。只读，不执行任何工具。
pub fn plan_replay(pool: &PgPool, manifest_sha256: &str) -> IntelResult<Option<ReplayPlan>> {
    let Some(stored) = load_manifest(pool, manifest_sha256)? else {
        return Ok(None);
    };
    let manifest: ResearchRunManifest = serde_json::from_value(stored.body.clone())
        .map_err(|error| IntelError::Invalid(format!("stored manifest decode: {error}")))?;

    let blocking_fields: Vec<String> = stored
        .missing_fields
        .iter()
        .filter(|field| {
            field.as_str() == "tool_binary_digests"
                || field.starts_with("tool_binary_digests[")
                || field.as_str() == "container_digest"
                || field.as_str() == "model_id"
                || field.as_str() == "model_provider"
                || field.as_str() == "task_input_sha256"
        })
        .cloned()
        .collect();

    let readiness = if !blocking_fields.is_empty() {
        "blocked"
    } else if stored.audit_reconstruction == state_str(ReproducibilityState::Complete)
        && stored.execution_replay == state_str(ReproducibilityState::Complete)
    {
        "replayable"
    } else {
        "audit-only"
    };

    Ok(Some(ReplayPlan {
        manifest_sha256: stored.manifest_sha256.clone(),
        readiness: readiness.to_string(),
        tools_to_reinvoke: manifest.tool_binary_digests.clone(),
        documents_to_refetch: manifest.retrieved_documents.clone(),
        evidence_to_recheck: manifest.source_evidence_hashes.keys().cloned().collect(),
        blocking_fields,
        execution_state: "NOT_EXECUTED".to_string(),
        baseline_output_sha256: manifest.final_report_sha256.clone(),
        note: if readiness == "replayable" {
            "重放输入齐备。执行重放需由操作者真正重跑并调用 record_replay 记录 outcome；本计划本身不构成重放证据。".to_string()
        } else if readiness == "audit-only" {
            "只能审计重建：执行重放所需的工具/运行时钉定不完整。".to_string()
        } else {
            "不能重放：关键输入缺失，先补齐 blocking_fields 再谈重放。".to_string()
        },
    }))
}

/// 一次重放尝试的入参。
#[derive(Debug, Clone)]
pub struct ReplayAttempt {
    /// 目标 Manifest 摘要。
    pub manifest_sha256: String,
    /// 谁执行的（操作者/驱动标识）。
    pub replayed_by: String,
    /// `tool-reinvocation`（真重跑）或 `recorded-only`（只对照记录）。
    pub replay_mode: String,
    /// `IDENTICAL` / `DIFFERENT` / `NOT_REPLAYABLE` / `FAILED`。
    pub outcome: String,
    /// 本次重跑产出的摘要（无产出可为 None）。
    pub output_sha256: Option<String>,
    /// 差异说明（结构化，可为 None）。
    pub output_diff: Option<Value>,
    /// 说明文字（必填，禁止空泛）。
    pub note: String,
}

/// 追加一条重放事件。Manifest 不可变，重放是事件而非更新。
pub fn record_replay(pool: &PgPool, attempt: &ReplayAttempt) -> IntelResult<RecordedReplay> {
    if attempt.replayed_by.trim().is_empty() {
        return Err(IntelError::Invalid(
            "replayed_by must be non-empty".to_string(),
        ));
    }
    if attempt.note.trim().is_empty() {
        return Err(IntelError::Invalid("note must be non-empty".to_string()));
    }
    if !matches!(
        attempt.replay_mode.as_str(),
        "tool-reinvocation" | "recorded-only"
    ) {
        return Err(IntelError::Invalid(format!(
            "unsupported replay_mode: {}",
            attempt.replay_mode
        )));
    }
    if !matches!(
        attempt.outcome.as_str(),
        "IDENTICAL" | "DIFFERENT" | "NOT_REPLAYABLE" | "FAILED"
    ) {
        return Err(IntelError::Invalid(format!(
            "unsupported outcome: {}",
            attempt.outcome
        )));
    }
    if let Some(digest) = attempt.output_sha256.as_deref() {
        if !is_sha256(digest) {
            return Err(IntelError::Invalid(
                "output_sha256 must be 64 lowercase hex characters".to_string(),
            ));
        }
    }
    // 诚实性闸：声明 IDENTICAL 必须有本次输出摘要可对，否则只是空口说法。
    if attempt.outcome == "IDENTICAL" && attempt.output_sha256.is_none() {
        return Err(IntelError::Invalid(
            "IDENTICAL requires the replayed output_sha256".to_string(),
        ));
    }

    let mut conn = pool.get()?;
    if conn
        .query_opt(
            "SELECT 1 FROM research_run_manifests WHERE manifest_sha256 = $1",
            &[&attempt.manifest_sha256],
        )?
        .is_none()
    {
        return Err(IntelError::Invalid(format!(
            "unknown manifest_sha256: {}",
            attempt.manifest_sha256
        )));
    }

    let replay_id = new_entity_id("rvp-");
    conn.execute(
        "INSERT INTO research_run_replays (\
             replay_id, manifest_sha256, replayed_by, replay_mode, outcome, \
             output_sha256, output_diff, note\
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
        &[
            &replay_id,
            &attempt.manifest_sha256,
            &attempt.replayed_by,
            &attempt.replay_mode,
            &attempt.outcome,
            &attempt.output_sha256,
            &attempt.output_diff,
            &attempt.note,
        ],
    )?;
    Ok(RecordedReplay {
        replay_id,
        manifest_sha256: attempt.manifest_sha256.clone(),
        outcome: attempt.outcome.clone(),
    })
}

/// 已记录重放事件的回执。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedReplay {
    /// 重放事件 ID。
    pub replay_id: String,
    /// 目标 Manifest 摘要。
    pub manifest_sha256: String,
    /// 记录的结果。
    pub outcome: String,
}

/// 对比基线与本次输出摘要，产出结构化差异说明。
///
/// 这是**摘要层面的比对**：只回答「产物是否逐字节一致」，不评价内容质量。
pub fn output_diff(baseline: Option<&str>, candidate: Option<&str>) -> Value {
    match (baseline, candidate) {
        (Some(a), Some(b)) => serde_json::json!({
            "baseline_sha256": a,
            "candidate_sha256": b,
            "identical": a == b,
            "baseline_present": true,
            "candidate_present": true,
        }),
        (Some(a), None) => serde_json::json!({
            "baseline_sha256": a,
            "candidate_sha256": Value::Null,
            "identical": false,
            "baseline_present": true,
            "candidate_present": false,
        }),
        (None, Some(b)) => serde_json::json!({
            "baseline_sha256": Value::Null,
            "candidate_sha256": b,
            "identical": false,
            "baseline_present": false,
            "candidate_present": true,
        }),
        (None, None) => serde_json::json!({
            "baseline_sha256": Value::Null,
            "candidate_sha256": Value::Null,
            "identical": false,
            "baseline_present": false,
            "candidate_present": false,
        }),
    }
}

fn validate_identity(identity: &CaptureIdentity) -> IntelResult<()> {
    if identity.run_id.trim().is_empty() {
        return Err(IntelError::Invalid("run_id must be non-empty".to_string()));
    }
    if identity.captured_at.trim().is_empty() {
        return Err(IntelError::Invalid(
            "captured_at must be non-empty".to_string(),
        ));
    }
    if !matches!(
        identity.execution_mode.as_str(),
        "host" | "container" | "mixed"
    ) {
        return Err(IntelError::Invalid(format!(
            "unsupported execution_mode: {}",
            identity.execution_mode
        )));
    }
    if identity.task_id.trim().is_empty() {
        return Err(IntelError::Invalid("task_id must be non-empty".to_string()));
    }
    Ok(())
}

/// 从 finding 的 evidence_refs 元素里取 evidence ID。字符串与对象两种形状都认。
fn evidence_ref_id(item: &Value) -> Option<&str> {
    if let Some(text) = item.as_str() {
        return (!text.trim().is_empty()).then_some(text);
    }
    item.get("evidence_id")
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
}

fn state_str(state: ReproducibilityState) -> &'static str {
    match state {
        ReproducibilityState::Complete => "COMPLETE",
        ReproducibilityState::Incomplete => "INCOMPLETE",
        ReproducibilityState::Blocked => "BLOCKED",
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_diff_is_symmetric_about_presence() {
        let same = output_diff(Some(&"a".repeat(64)), Some(&"a".repeat(64)));
        assert_eq!(same["identical"], Value::Bool(true));
        let differ = output_diff(Some(&"a".repeat(64)), Some(&"b".repeat(64)));
        assert_eq!(differ["identical"], Value::Bool(false));
        let missing = output_diff(Some(&"a".repeat(64)), None);
        assert_eq!(missing["candidate_present"], Value::Bool(false));
        assert_eq!(missing["identical"], Value::Bool(false), "缺产出不是一致");
        let nothing = output_diff(None, None);
        assert_eq!(nothing["baseline_present"], Value::Bool(false));
    }

    #[test]
    fn identity_validation_rejects_blank_and_unknown_mode() {
        let bad = CaptureIdentity {
            run_id: "  ".into(),
            captured_at: "2026-12-01T00:00:00Z".into(),
            execution_mode: "host".into(),
            task_id: "task-1".into(),
        };
        assert!(validate_identity(&bad).is_err());
        let bad_mode = CaptureIdentity {
            run_id: "run-1".into(),
            captured_at: "2026-12-01T00:00:00Z".into(),
            execution_mode: "vm".into(),
            task_id: "task-1".into(),
        };
        assert!(validate_identity(&bad_mode).is_err());
    }

    #[test]
    fn sha256_gate_rejects_uppercase_and_short() {
        assert!(is_sha256(&"a".repeat(64)));
        assert!(!is_sha256(&"A".repeat(64)));
        assert!(!is_sha256(&"a".repeat(63)));
    }

    #[test]
    fn evidence_ref_accepts_both_shapes_and_rejects_blank() {
        assert_eq!(evidence_ref_id(&serde_json::json!("ev-1")), Some("ev-1"));
        assert_eq!(
            evidence_ref_id(&serde_json::json!({"evidence_id": "ev-2"})),
            Some("ev-2")
        );
        assert_eq!(evidence_ref_id(&serde_json::json!("  ")), None);
        assert_eq!(evidence_ref_id(&serde_json::json!({"other": 1})), None);
    }
}
