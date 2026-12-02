//! 执行期钉定采集（P5 12 个钉定字段的执行侧来源）。
//!
//! 背景：`intel-db::run_pins` 提供了钉定的**存储与合并**语义，但谁来写下它们？
//! 这个模块就是那个「谁」——它把 agent 运行过程中真实存在的东西（目标文本、
//! 规划器身份、装配上下文、已执行工具、轨迹）转换成一份 [`ExecutionPins`]，
//! 由调用方交给 `rp-manifest pin` 落库或直接喂给 `intel-db`。
//!
//! 设计纪律（与 P5 报告一致）：
//!
//! 1. **不发明**。每一项要么来自运行期可见的事实，要么留 `None`。缺字段进
//!    `missing_fields`，不补默认值、不猜版本号。
//! 2. **可核对**。每项都是可复算的摘要或可枚举的身份字符串；不存自由文本理由。
//! 3. **不存凭据**。API key、token 从不进入本模块的输入面。
//!
//! 关于「能不能省」的判断：`task_input_sha256` / `normalized_input_sha256` 来自
//! 目标文本（执行期确知）；`planner_version` 来自规划器自报的类型名与模式；
//! `tool_binary_digests` 来自**实际执行过的**工具清单（不是可用工具清单）；
//! `execution_trace_sha256` 来自步骤轨迹的规范化序列化。没有执行就没有摘要——
//! 这正是它作为「这次真跑过什么」的证据的原因。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use tool_registry::hash::sha256_hex;

/// 执行期可观测到的钉定集合。全部字段为 `None`/空时表示「这次运行什么都没钉」。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionPins {
    /// 原始目标文本摘要。
    pub task_input_sha256: Option<String>,
    /// 归一化目标文本摘要（大小写与空白折叠后）。
    pub normalized_input_sha256: Option<String>,
    /// 规划产出摘要（每轮 PlanStep 序列的规范化摘要）。
    pub research_plan_sha256: Option<String>,
    /// 规划器身份（实现名 + 模式）。
    pub planner_version: Option<String>,
    /// 提示词物料摘要（系统提示与工具简介的规范化摘要；无提示词时为 None）。
    pub prompt_bundle_sha256: Option<String>,
    /// 模型提供方（仅 LLM 规划器有）。
    pub model_provider: Option<String>,
    /// 模型标识（仅 LLM 规划器有）。
    pub model_id: Option<String>,
    /// 模型参数摘要（温度/上限等；仅 LLM 规划器有）。
    pub model_parameters_sha256: Option<String>,
    /// 执行期工具清单摘要（工具 ID + 版本的规范化摘要）。
    pub tool_manifest_digest: Option<String>,
    /// 实际执行过的工具 → 二进制/源码摘要。
    pub tool_binary_digests: BTreeMap<String, String>,
    /// 执行位置。
    pub execution_mode: String,
    /// 运行时身份摘要。
    pub runtime_digest: Option<String>,
    /// 容器镜像摘要（container/mixed 时必需）。
    pub container_digest: Option<String>,
    /// 检索索引代次。
    pub retrieval_index_version: Option<String>,
    /// 知识快照摘要。
    pub knowledge_snapshot_digest: Option<String>,
    /// 工作流定义版本。
    pub workflow_definition_version: Option<String>,
    /// 步骤轨迹摘要。
    pub execution_trace_sha256: Option<String>,
    /// 环境元数据摘要。
    pub environment_metadata_sha256: Option<String>,
    /// 非确定性成分。
    pub nondeterministic_components: Vec<String>,
}

impl ExecutionPins {
    /// 执行期必然确知的两项：目标原文与归一化后的目标。
    ///
    /// 归一化只做「大小写折叠 + 连续空白压一格 + 首尾裁剪」——这些变换不改变
    /// 语义，所以同一个目标换个排版仍是同一个输入。不做同义词、不去标点。
    pub fn from_goal(goal: &str, execution_mode: &str) -> Self {
        let normalized = normalize_goal(goal);
        Self {
            task_input_sha256: Some(sha256_hex(goal.as_bytes())),
            normalized_input_sha256: Some(sha256_hex(normalized.as_bytes())),
            execution_mode: execution_mode.to_string(),
            ..Self::default()
        }
    }

    /// 记录规划器身份。`mode` 是 CLI 选择的模式（auto/keyword/llm），
    /// `implementation` 是真正跑起来的实现名——两者一起才说明「这次是谁在规划」。
    pub fn with_planner(mut self, implementation: &str, mode: &str) -> Self {
        if implementation.trim().is_empty() || mode.trim().is_empty() {
            return self;
        }
        self.planner_version = Some(format!("{implementation}/{mode}"));
        self
    }

    /// 记录模型身份（仅当真的调用了模型）。缺任何一项就不写——半套模型身份
    /// 比没有更糟，因为它看起来像已钉定。
    pub fn with_model(
        mut self,
        provider: Option<&str>,
        model_id: Option<&str>,
        parameters: Option<&Value>,
    ) -> Self {
        let (Some(provider), Some(model_id)) = (provider, model_id) else {
            return self;
        };
        if provider.trim().is_empty() || model_id.trim().is_empty() {
            return self;
        }
        self.model_provider = Some(provider.to_string());
        self.model_id = Some(model_id.to_string());
        if let Some(parameters) = parameters {
            self.model_parameters_sha256 = Some(canonical_sha256(parameters));
        }
        self
    }

    /// 记录提示词物料摘要。空物料不算钉定。
    pub fn with_prompt_bundle(mut self, bundle: &Value) -> Self {
        if is_empty_bundle(bundle) {
            return self;
        }
        self.prompt_bundle_sha256 = Some(canonical_sha256(bundle));
        self
    }

    /// 记录**实际执行过**的工具。传入可用工具清单是错的——那会把「本可以调用
    /// 但没调用」的工具也记成已钉定。
    pub fn with_executed_tools<I, S>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = (S, S, Option<S>)>,
        S: AsRef<str>,
    {
        let mut digests = BTreeMap::new();
        let mut identities = Vec::new();
        for (tool_id, version, binary_digest) in tools {
            let tool_id = tool_id.as_ref().trim();
            let version = version.as_ref().trim();
            if tool_id.is_empty() || version.is_empty() {
                continue;
            }
            identities.push(format!("{tool_id}@{version}"));
            // 有二进制摘要就记；没有的从 digests 里缺席，而不是记一个假摘要。
            if let Some(digest) = binary_digest
                .as_ref()
                .map(|d| d.as_ref().trim())
                .filter(|d| !d.is_empty())
            {
                digests.insert(tool_id.to_string(), digest.to_string());
            }
        }
        if !identities.is_empty() {
            identities.sort();
            self.tool_manifest_digest = Some(sha256_hex(identities.join("\n").as_bytes()));
        }
        self.tool_binary_digests = digests;
        self
    }

    /// 记录规划产出的摘要（每轮的步骤序列）。
    pub fn with_plan(mut self, plan: &Value) -> Self {
        if plan.is_null() {
            return self;
        }
        self.research_plan_sha256 = Some(canonical_sha256(plan));
        self
    }

    /// 记录步骤轨迹摘要。轨迹为空时不写：空轨迹不是「执行过」。
    pub fn with_trace(mut self, trace: &Value) -> Self {
        let empty = trace.is_null()
            || trace.as_array().is_some_and(|items| items.is_empty())
            || trace.as_object().is_some_and(|map| map.is_empty());
        if empty {
            return self;
        }
        self.execution_trace_sha256 = Some(canonical_sha256(trace));
        self
    }

    /// 记录运行时与环境身份。
    pub fn with_runtime(
        mut self,
        runtime: Option<&str>,
        container: Option<&str>,
        environment: Option<&str>,
    ) -> Self {
        if let Some(runtime) = runtime.filter(|v| !v.trim().is_empty()) {
            self.runtime_digest = Some(runtime.to_string());
        }
        if let Some(container) = container.filter(|v| !v.trim().is_empty()) {
            self.container_digest = Some(container.to_string());
        }
        if let Some(environment) = environment.filter(|v| !v.trim().is_empty()) {
            self.environment_metadata_sha256 = Some(sha256_hex(environment.as_bytes()));
        }
        self
    }

    /// 列出仍然缺失的钉定字段（稳定字典序，与评估器口径一致）。
    pub fn missing_fields(&self) -> Vec<String> {
        let mut missing = Vec::new();
        macro_rules! check {
            ($field:expr, $value:expr) => {
                if $value.is_none() {
                    missing.push($field.to_string());
                }
            };
        }
        check!("task_input_sha256", self.task_input_sha256);
        check!("normalized_input_sha256", self.normalized_input_sha256);
        check!("research_plan_sha256", self.research_plan_sha256);
        check!("planner_version", self.planner_version);
        check!("prompt_bundle_sha256", self.prompt_bundle_sha256);
        check!("model_provider", self.model_provider);
        check!("model_id", self.model_id);
        check!("model_parameters_sha256", self.model_parameters_sha256);
        check!("tool_manifest_digest", self.tool_manifest_digest);
        if self.tool_binary_digests.is_empty() {
            missing.push("tool_binary_digests".to_string());
        }
        check!("runtime_digest", self.runtime_digest);
        check!("retrieval_index_version", self.retrieval_index_version);
        check!("knowledge_snapshot_digest", self.knowledge_snapshot_digest);
        check!(
            "workflow_definition_version",
            self.workflow_definition_version
        );
        check!("execution_trace_sha256", self.execution_trace_sha256);
        check!(
            "environment_metadata_sha256",
            self.environment_metadata_sha256
        );
        missing.sort();
        missing
    }
}

/// 目标文本归一化（不改变语义的折叠）。
pub fn normalize_goal(goal: &str) -> String {
    goal.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// 规范化 JSON 的 SHA-256：键序固定、无多余空白，同一语义同一摘要。
pub fn canonical_sha256(value: &Value) -> String {
    sha256_hex(canonical_bytes(value).as_slice())
}

/// 规范化序列化（键按字典序递归排序）。
pub fn canonical_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(&canonicalize(value)).unwrap_or_default()
}

/// 递归排序对象键，保证同一语义同一字节序列。
pub fn canonicalize(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut sorted = serde_json::Map::new();
            for key in keys {
                sorted.insert(key.clone(), canonicalize(&map[key]));
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonicalize).collect()),
        other => other.clone(),
    }
}

fn is_empty_bundle(bundle: &Value) -> bool {
    match bundle {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn goal_pins_are_always_present_and_formatting_stable() {
        let a = ExecutionPins::from_goal("Scan  the  TARGET for TLS", "host");
        let b = ExecutionPins::from_goal("scan the target for tls", "host");
        assert_eq!(
            a.normalized_input_sha256, b.normalized_input_sha256,
            "排版差异不得改变归一化摘要"
        );
        assert_ne!(
            a.task_input_sha256, b.task_input_sha256,
            "原文摘要必须区分原始字节"
        );
        assert_eq!(a.execution_mode, "host");
    }

    #[test]
    fn half_a_model_identity_is_not_a_pin() {
        let pins = ExecutionPins::from_goal("g", "host").with_model(
            Some("local"),
            None,
            Some(&json!({"temperature": 0.2})),
        );
        assert!(pins.model_provider.is_none(), "缺模型 ID 时不得只记提供方");
        assert!(pins.model_id.is_none());
        assert!(pins.model_parameters_sha256.is_none());
    }

    #[test]
    fn only_executed_tools_are_pinned() {
        let pins = ExecutionPins::from_goal("g", "host").with_executed_tools(vec![
            (
                "rip.kb.keyword_search",
                "0.1.0",
                Some("a".repeat(64).as_str()),
            ),
            ("rip.never.ran", "0.1.0", None),
        ]);
        assert!(
            pins.tool_binary_digests
                .contains_key("rip.kb.keyword_search"),
            "执行过的工具必须钉定"
        );
        assert!(
            !pins.tool_binary_digests.contains_key("rip.never.ran"),
            "没跑过的工具不得出现在二进制摘要表里"
        );
        assert!(pins.tool_manifest_digest.is_some(), "工具清单摘要应可算");
    }

    #[test]
    fn empty_trace_and_empty_prompt_are_not_pins() {
        let pins = ExecutionPins::from_goal("g", "host")
            .with_trace(&json!([]))
            .with_prompt_bundle(&json!({}))
            .with_plan(&Value::Null);
        assert!(pins.execution_trace_sha256.is_none(), "空轨迹不是执行证据");
        assert!(pins.prompt_bundle_sha256.is_none(), "空物料不是提示词钉定");
        assert!(pins.research_plan_sha256.is_none());
    }

    #[test]
    fn canonical_form_ignores_key_order() {
        let left = json!({"b": 2, "a": {"d": 4, "c": 3}});
        let right = json!({"a": {"c": 3, "d": 4}, "b": 2});
        assert_eq!(canonical_sha256(&left), canonical_sha256(&right));
        assert_ne!(canonical_sha256(&left), canonical_sha256(&json!({"a": 1})));
    }

    #[test]
    fn missing_fields_are_listed_honestly() {
        let pins =
            ExecutionPins::from_goal("g", "host").with_planner("KeywordSearchPlanner", "keyword");
        let missing = pins.missing_fields();
        assert!(!missing.contains(&"planner_version".to_string()));
        assert!(missing.contains(&"research_plan_sha256".to_string()));
        assert!(missing.contains(&"tool_binary_digests".to_string()));
        let mut sorted = missing.clone();
        sorted.sort();
        assert_eq!(missing, sorted, "缺失清单必须稳定有序");
    }
}
