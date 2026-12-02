//! 运行执行期钉定的记录与读取面（P5 钉定字段补齐）。
//!
//! 为什么需要这一层：V0023 的 Manifest 是**采集结果**——它从数据库已有事实推导。
//! 但真实运行需要的 12 个钉定字段（任务输入摘要、plan 摘要、planner/prompt/model
//! 身份、工具二进制摘要、运行时与容器摘要、执行轨迹摘要）**不是可推导的**：
//! 它们是执行那一刻的事实，事后无法从报告反推。此前没有任何组件记录它们，
//! 于是生产 Manifest 注定永远 INCOMPLETE。
//!
//! 本模块把两类事实分开：
//!
//! - **pins**：执行期原始记录（本模块写，写入即冻结，不可 UPDATE）。
//! - **derived**：能从 PG 现算的语料身份（[`compute_knowledge_snapshot_digest`]）。
//!
//! 采集时 pins 优先于调用方传参——调用方可以在命令行上写任何东西，只有 pins
//! 是执行时落下的。两者都没有的字段仍然留空并进 `missing_fields`。
//!
//! 红线：不存凭据（没有 api key / token 列），不改历史（UPDATE/DELETE 被触发器拒），
//! 空串不算「有值」。

use crate::{new_entity_id, IntelError, IntelResult, PgPool};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// 一次运行执行期的钉定记录（写入即冻结）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunPins {
    /// 原始任务输入 SHA-256。
    pub task_input_sha256: Option<String>,
    /// 归一化后任务输入 SHA-256。
    pub normalized_input_sha256: Option<String>,
    /// 研究计划 SHA-256。
    pub research_plan_sha256: Option<String>,
    /// Planner 实现/版本字符串。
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
    /// 执行位置：`host` / `container` / `mixed`。
    pub execution_mode: String,
    /// 运行时实现/版本身份。
    pub runtime_digest: Option<String>,
    /// 容器镜像摘要（container/mixed 必填）。
    pub container_digest: Option<String>,
    /// 检索索引代次/版本。
    pub retrieval_index_version: Option<String>,
    /// 知识语料快照摘要（也可由 [`compute_knowledge_snapshot_digest`] 现算）。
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

impl RunPins {
    /// 空串归一为 `None`：空串是「假装记录了」，不是「有值」。
    fn normalized(mut self) -> Self {
        fn clean(value: Option<String>) -> Option<String> {
            value.filter(|text| !text.trim().is_empty())
        }
        self.task_input_sha256 = clean(self.task_input_sha256);
        self.normalized_input_sha256 = clean(self.normalized_input_sha256);
        self.research_plan_sha256 = clean(self.research_plan_sha256);
        self.planner_version = clean(self.planner_version);
        self.prompt_bundle_sha256 = clean(self.prompt_bundle_sha256);
        self.model_provider = clean(self.model_provider);
        self.model_id = clean(self.model_id);
        self.model_parameters_sha256 = clean(self.model_parameters_sha256);
        self.tool_manifest_digest = clean(self.tool_manifest_digest);
        self.runtime_digest = clean(self.runtime_digest);
        self.container_digest = clean(self.container_digest);
        self.retrieval_index_version = clean(self.retrieval_index_version);
        self.knowledge_snapshot_digest = clean(self.knowledge_snapshot_digest);
        self.workflow_definition_version = clean(self.workflow_definition_version);
        self.execution_trace_sha256 = clean(self.execution_trace_sha256);
        self.environment_metadata_sha256 = clean(self.environment_metadata_sha256);
        self.nondeterministic_components
            .retain(|item| !item.trim().is_empty());
        self
    }

    fn digest_fields(&self) -> [(&'static str, Option<&String>); 9] {
        [
            ("task_input_sha256", self.task_input_sha256.as_ref()),
            (
                "normalized_input_sha256",
                self.normalized_input_sha256.as_ref(),
            ),
            ("research_plan_sha256", self.research_plan_sha256.as_ref()),
            ("prompt_bundle_sha256", self.prompt_bundle_sha256.as_ref()),
            (
                "model_parameters_sha256",
                self.model_parameters_sha256.as_ref(),
            ),
            ("tool_manifest_digest", self.tool_manifest_digest.as_ref()),
            (
                "knowledge_snapshot_digest",
                self.knowledge_snapshot_digest.as_ref(),
            ),
            (
                "execution_trace_sha256",
                self.execution_trace_sha256.as_ref(),
            ),
            (
                "environment_metadata_sha256",
                self.environment_metadata_sha256.as_ref(),
            ),
        ]
    }
}

/// 钉定写入回执。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedPins {
    /// 钉定行 ID。
    pub pin_id: String,
    /// 运行 ID。
    pub run_id: String,
    /// 本行版本（同 run 递增）。
    pub pin_version: i32,
}

/// 记录一次运行的执行期钉定。同 run 重复记录会产生新版本，旧版本保留。
pub fn record_pins(
    pool: &PgPool,
    run_id: &str,
    pins: &RunPins,
    recorded_by: &str,
) -> IntelResult<RecordedPins> {
    if run_id.trim().is_empty() {
        return Err(IntelError::Invalid("run_id must be non-empty".to_string()));
    }
    if recorded_by.trim().is_empty() {
        return Err(IntelError::Invalid(
            "recorded_by must be non-empty".to_string(),
        ));
    }
    let pins = pins.clone().normalized();
    if !matches!(pins.execution_mode.as_str(), "host" | "container" | "mixed") {
        return Err(IntelError::Invalid(format!(
            "unsupported execution_mode: {}",
            pins.execution_mode
        )));
    }
    if pins.execution_mode != "host" && pins.container_digest.is_none() {
        return Err(IntelError::Invalid(format!(
            "{} execution requires a container_digest; an unpinned image cannot be replayed",
            pins.execution_mode
        )));
    }
    for (field, value) in pins.digest_fields() {
        if let Some(digest) = value {
            if !is_sha256(digest) {
                return Err(IntelError::Invalid(format!(
                    "{field} must be 64 lowercase hex characters"
                )));
            }
        }
    }
    for (tool, digest) in &pins.tool_binary_digests {
        if tool.trim().is_empty() {
            return Err(IntelError::Invalid(
                "tool_binary_digests contains an empty tool id".to_string(),
            ));
        }
        if !is_sha256(digest) {
            return Err(IntelError::Invalid(format!(
                "tool_binary_digests[{tool}] must be 64 lowercase hex characters"
            )));
        }
    }
    // 工具表允许为空：pin 版本是增量补记，常见形态就是只补一两个字段
    // （例如事后补记 retrieval_index_version）。空工具表不会变成「已钉定」的
    // 假象——采集时 tool_binary_digests 仍进 missing_fields，评估照旧 INCOMPLETE。

    let mut conn = pool.get()?;
    let mut tx = conn.transaction()?;
    // 版本号在同一 run 内递增；唯一索引兜底并发。
    let next_version: i32 = tx
        .query_opt(
            "SELECT COALESCE(MAX(pin_version), 0) + 1 FROM research_run_pins WHERE run_id = $1",
            &[&run_id],
        )?
        .map(|row| row.get(0))
        .unwrap_or(1);
    let pin_id = new_entity_id("pin-");
    let tool_digests = serde_json::to_value(&pins.tool_binary_digests)
        .map_err(|error| IntelError::Invalid(format!("tool_binary_digests: {error}")))?;
    let nondeterminism = serde_json::to_value(&pins.nondeterministic_components)
        .map_err(|error| IntelError::Invalid(format!("nondeterministic_components: {error}")))?;

    tx.execute(
        "INSERT INTO research_run_pins (\
             pin_id, run_id, pin_version, task_input_sha256, normalized_input_sha256, \
             research_plan_sha256, planner_version, prompt_bundle_sha256, model_provider, \
             model_id, model_parameters_sha256, tool_manifest_digest, tool_binary_digests, \
             execution_mode, runtime_digest, container_digest, retrieval_index_version, \
             knowledge_snapshot_digest, workflow_definition_version, execution_trace_sha256, \
             environment_metadata_sha256, nondeterministic_components, recorded_by\
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23)",
        &[
            &pin_id,
            &run_id,
            &next_version,
            &pins.task_input_sha256,
            &pins.normalized_input_sha256,
            &pins.research_plan_sha256,
            &pins.planner_version,
            &pins.prompt_bundle_sha256,
            &pins.model_provider,
            &pins.model_id,
            &pins.model_parameters_sha256,
            &pins.tool_manifest_digest,
            &tool_digests,
            &pins.execution_mode,
            &pins.runtime_digest,
            &pins.container_digest,
            &pins.retrieval_index_version,
            &pins.knowledge_snapshot_digest,
            &pins.workflow_definition_version,
            &pins.execution_trace_sha256,
            &pins.environment_metadata_sha256,
            &nondeterminism,
            &recorded_by,
        ],
    )?;
    tx.commit()?;
    Ok(RecordedPins {
        pin_id,
        run_id: run_id.to_string(),
        pin_version: next_version,
    })
}

/// 读某次运行的**累积**钉定（无记录返回 None）。
///
/// 语义是累加而不是取最后一行：pin 版本是同一次运行在不同时刻补记的增量，
/// 后写的覆盖同名字段，没写的保留先前值。只取最新一行会把先前记下的
/// task_input / plan / model 等字段凭空丢掉——那是数据丢失，不是更新。
pub fn latest_pins(pool: &PgPool, run_id: &str) -> IntelResult<Option<RunPins>> {
    if run_id.trim().is_empty() {
        return Err(IntelError::Invalid("run_id must be non-empty".to_string()));
    }
    let mut conn = pool.get()?;
    let rows = conn.query(
        "SELECT task_input_sha256, normalized_input_sha256, research_plan_sha256, \
                planner_version, prompt_bundle_sha256, model_provider, model_id, \
                model_parameters_sha256, tool_manifest_digest, tool_binary_digests, \
                execution_mode, runtime_digest, container_digest, retrieval_index_version, \
                knowledge_snapshot_digest, workflow_definition_version, execution_trace_sha256, \
                environment_metadata_sha256, nondeterministic_components \
         FROM research_run_pins WHERE run_id = $1 ORDER BY pin_version ASC",
        &[&run_id],
    )?;
    if rows.is_empty() {
        return Ok(None);
    }
    let mut merged = RunPins::default();
    for row in rows {
        // 逐字段「有值则覆盖」：增量补记的最常见形态就是只带一两个字段。
        macro_rules! merge {
            ($field:ident, $idx:expr) => {{
                let value: Option<String> = row.get($idx);
                if value.is_some() {
                    merged.$field = value;
                }
            }};
        }
        merge!(task_input_sha256, 0);
        merge!(normalized_input_sha256, 1);
        merge!(research_plan_sha256, 2);
        merge!(planner_version, 3);
        merge!(prompt_bundle_sha256, 4);
        merge!(model_provider, 5);
        merge!(model_id, 6);
        merge!(model_parameters_sha256, 7);
        merge!(tool_manifest_digest, 8);
        let tools = decode_map(row.get::<_, Value>(9));
        if !tools.is_empty() {
            merged.tool_binary_digests = tools;
        }
        let mode: String = row.get(10);
        if !mode.trim().is_empty() {
            merged.execution_mode = mode;
        }
        merge!(runtime_digest, 11);
        merge!(container_digest, 12);
        merge!(retrieval_index_version, 13);
        merge!(knowledge_snapshot_digest, 14);
        merge!(workflow_definition_version, 15);
        merge!(execution_trace_sha256, 16);
        merge!(environment_metadata_sha256, 17);
        let nondeterminism = decode_list(row.get::<_, Value>(18));
        if !nondeterminism.is_empty() {
            merged.nondeterministic_components = nondeterminism;
        }
    }
    Ok(Some(merged))
}

/// 从 PG 现算知识语料快照摘要。
///
/// 这不是「猜」：它由语料自身的身份决定——各表行数、最新变更时刻、以及按 ID
/// 排序后的内容哈希串。相同语料同摘要，语料一变摘要就变。语料在两个不同数据库
/// 实例上只要内容一致就得到同一摘要，因此它可以作为「重放时读的是同一份知识」
/// 的判据。
///
/// 覆盖 5 张权威表：knowledge_cards / knowledge_entity_refs / knowledge_relations /
/// knowledge_entity_sources / knowledge_evidence_provenance。
pub fn compute_knowledge_snapshot_digest(pool: &PgPool) -> IntelResult<String> {
    let mut conn = pool.get()?;
    corpus_fingerprint(&mut *conn).map(|corpus| sha256_hex(corpus.as_bytes()))
}

/// 语料指纹的原始字符串（同一快照内确定）。
///
/// 单独暴露的原因：确定性只能对**同一数据库快照**断言。跨调用比较会读到
/// 并发写入的中间态，那不是函数不确定，而是语料在变。想验证确定性，请在
/// REPEATABLE READ 事务里调用两次这个函数。
pub fn corpus_fingerprint<T>(conn: &mut T) -> IntelResult<String>
where
    T: postgres::GenericClient,
{
    // 单查询、服务端聚合：不在客户端拉 2 万行。ORDER BY 保证确定性；
    // 各段之间用固定分隔符，避免不同切分拼出同一字符串。
    let row = conn.query_one(
        "SELECT concat_ws('|', \
             'cards',     (SELECT count(*) FROM knowledge_cards), \
                          COALESCE((SELECT max(updated_at)::text FROM knowledge_cards), '-'), \
                          COALESCE((SELECT md5(string_agg(knowledge_id, ',' ORDER BY knowledge_id)) \
                                    FROM knowledge_cards), '-'), \
             'entities',  (SELECT count(*) FROM knowledge_entity_refs), \
                          COALESCE((SELECT md5(string_agg(entity_type || ':' || canonical_key, ',' \
                                                          ORDER BY entity_type, canonical_key)) \
                                    FROM knowledge_entity_refs), '-'), \
             'relations', (SELECT count(*) FROM knowledge_relations), \
                          COALESCE((SELECT md5(string_agg(src_id || '>' || dst_id || ':' || relation_type || ':' || review_status, ',' \
                                                          ORDER BY src_id, dst_id, relation_type, review_status)) \
                                    FROM knowledge_relations), '-'), \
             'sources',   (SELECT count(*) FROM knowledge_entity_sources), \
                          COALESCE((SELECT md5(string_agg(source_system || ':' || source_entity_id || ':' || source_version, ',' \
                                                          ORDER BY source_system, source_entity_id, source_version)) \
                                    FROM knowledge_entity_sources), '-'), \
             'evidence',  (SELECT count(*) FROM knowledge_evidence_provenance), \
                          COALESCE((SELECT md5(string_agg(content_hash, ',' ORDER BY content_hash)) \
                                    FROM knowledge_evidence_provenance), '-') \
         ) AS corpus",
        &[],
    )?;
    let corpus: String = row.get(0);
    Ok(corpus)
}

/// 从向量表读检索索引代次（无向量行时返回 None，不编造版本号）。
pub fn detect_retrieval_index_version(pool: &PgPool) -> IntelResult<Option<String>> {
    let mut conn = pool.get()?;
    let row = conn.query_opt(
        "SELECT embedding_model_id, embedding_version, count(*) \
         FROM knowledge_card_vectors GROUP BY embedding_model_id, embedding_version \
         ORDER BY count(*) DESC, embedding_model_id LIMIT 1",
        &[],
    )?;
    Ok(row.map(|row| {
        let model: String = row.get(0);
        let version: String = row.get(1);
        let count: i64 = row.get(2);
        format!("{model}@{version}+{count}")
    }))
}

fn decode_map(value: Value) -> BTreeMap<String, String> {
    value
        .as_object()
        .map(|map| {
            map.iter()
                .filter_map(|(key, item)| item.as_str().map(|text| (key.clone(), text.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn decode_list(value: Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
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
    fn blank_values_are_not_recorded_values() {
        let pins = RunPins {
            task_input_sha256: Some("   ".to_string()),
            planner_version: Some(String::new()),
            model_id: Some("qwen".to_string()),
            nondeterministic_components: vec!["  ".to_string(), "sampling".to_string()],
            ..RunPins::default()
        }
        .normalized();
        assert!(pins.task_input_sha256.is_none(), "空串不得算有值");
        assert!(pins.planner_version.is_none());
        assert_eq!(pins.model_id.as_deref(), Some("qwen"));
        assert_eq!(pins.nondeterministic_components, vec!["sampling"]);
    }

    #[test]
    fn digest_shape_gate_is_strict() {
        assert!(is_sha256(&"a".repeat(64)));
        assert!(!is_sha256(&"A".repeat(64)));
        assert!(!is_sha256(&"a".repeat(63)));
        assert!(!is_sha256(""));
    }
}
