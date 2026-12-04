//! Ingestion Engine 模块契约（L1）。
//!
//! 职责：把外部来源条目（catalog_entry / document / skill_candidate）规范化成
//! 统一入库形态并交给 [`crate::knowledge_store::KnowledgeStore`] 落库；本模块
//! **不持有**知识卡，只做归一化与幂等键计算。数据归属：归一化结果的知识卡
//! 归属 Knowledge Store，本模块只拥有「摄取作业状态」这一份数据。

use serde_json::Value;

use crate::error::ContractError;
use crate::ContractSpec;

/// Ingestion Engine 契约版本。
pub const VERSION: &str = "1.0.0";

/// Ingestion Engine 契约元数据。
pub const CONTRACT: ContractSpec = ContractSpec {
    module: "ingestion",
    version: VERSION,
    methods: &["submit", "status", "normalize"],
};

/// 摄取作业状态（机器可序列化，供状态查询返回）。
pub type IngestionStatus = Value;

/// 摄取端口：归一化外部来源条目并生成入库形态。
pub trait Ingestion: Send + Sync {
    /// 提交一个摄取作业，返回作业 id（幂等键由实现方按 content_sha256 决定）。
    fn submit(&self, source_entry: &Value) -> Result<String, ContractError>;

    /// 查询摄取作业状态。
    fn status(&self, job_id: &str) -> Result<IngestionStatus, ContractError>;

    /// 归一化一条来源条目为知识卡形态（不落库，纯函数契约）。
    fn normalize(&self, source_entry: &Value) -> Result<Value, ContractError>;
}
