//! Evaluation Engine 模块契约（L1）。
//!
//! 职责：知识/检索质量评估与评分。现状分散在 `quality-engine` /
//! `research-engine::capabilities::evaluator` / `context-broker/src/intent.rs`
//! 三处，本契约是其统一端口面。数据归属：评估结果（评分、等级、维度分解）
//! 的唯一写入方是本模块；被评估对象由其它模块提供（只读引用）。

use serde_json::Value;

use crate::error::ContractError;
use crate::ContractSpec;

/// Evaluation Engine 契约版本。
pub const VERSION: &str = "1.0.0";

/// Evaluation Engine 契约元数据。
pub const CONTRACT: ContractSpec = ContractSpec {
    module: "evaluation",
    version: VERSION,
    methods: &["score", "grade", "evaluate_dimensions"],
};

/// 评估端口（唯一写入方：评估结果）。
pub trait Evaluation: Send + Sync {
    /// 按权重对输入打分（返回数值分数 + 维度分解）。
    fn score(&self, input: &Value, weights: &Value) -> Result<Value, ContractError>;

    /// 按阈值把分数归为质量等级（A/B/C/D）。
    fn grade(&self, score: &Value) -> Result<Value, ContractError>;

    /// 多维评估（按 coverage 维度逐维打分）。
    fn evaluate_dimensions(&self, input: &Value) -> Result<Value, ContractError>;
}
