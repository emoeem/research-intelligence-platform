//! Knowledge Graph 模块契约（L1）。
//!
//! 职责：实体关系图上的候选边与审核（near-duplicate / 语义相似只产候选边，
//! 不自动合并），STIX 对象导出。与 [`crate::entity_relation`] 分工：
//! Entity & Relation 负责实体/关系的**登记写入**，Knowledge Graph 负责
//! **候选边、审核与导出**（读取为主）。数据归属：候选边与审核日志的唯一
//! 写入方是本模块；已批准实体/关系边归属 Entity & Relation。

use serde_json::Value;

use crate::error::ContractError;
use crate::ContractSpec;

/// Knowledge Graph 契约版本。
pub const VERSION: &str = "1.0.0";

/// Knowledge Graph 契约元数据。
pub const CONTRACT: ContractSpec = ContractSpec {
    module: "knowledge-graph",
    version: VERSION,
    methods: &["project_candidates", "review_candidate", "export_stix"],
};

/// 知识图谱端口（候选边 + 审核 + 导出；唯一写入方 = 候选边与审核日志）。
pub trait KnowledgeGraph: Send + Sync {
    /// 投射候选边（near-duplicate / 语义相似；不自动合并）。
    fn project_candidates(&self, workspace_id: &str) -> Result<Vec<Value>, ContractError>;

    /// 审核一条候选边（approve/reject，写审核日志）。
    fn review_candidate(&self, candidate_id: &str, decision: &Value) -> Result<(), ContractError>;

    /// 导出已批准 STIX 对象。
    fn export_stix(&self, filter: &Value) -> Result<Vec<Value>, ContractError>;
}
