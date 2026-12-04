//! Knowledge Store 模块契约（L1 最上游，唯一知识写入方）。
//!
//! 数据归属：本模块是**所有知识卡数据的唯一写入方**。其它九个 L1 模块（以及
//! 任何 L2+ 模块）不得直写知识卡表，只能通过本 trait 的方法写入。见契约文档
//! `contracts/knowledge-store.md` 与数据归属矩阵（交付物 03）。

use serde_json::Value;

use crate::error::ContractError;
use crate::ContractSpec;

/// Knowledge Store 契约版本。
pub const VERSION: &str = "1.0.0";

/// Knowledge Store 契约元数据。
pub const CONTRACT: ContractSpec = ContractSpec {
    module: "knowledge-store",
    version: VERSION,
    methods: &["create", "get", "update", "list", "delete"],
};

/// 知识卡读写端口（L1 最上游，唯一写入方）。
pub trait KnowledgeStore: Send + Sync {
    /// 创建知识卡，返回知识卡 id（稳定 `kc-` 前缀）。
    fn create(&self, card: &Value) -> Result<String, ContractError>;

    /// 按 id 读一张知识卡。
    fn get(&self, id: &str) -> Result<Value, ContractError>;

    /// 按 id 更新一张知识卡（部分字段合并，其余字段保留）。
    fn update(&self, id: &str, patch: &Value) -> Result<Value, ContractError>;

    /// 按过滤条件列知识卡（谓词由调用方以 JSON 表达，排序/分页在谓词内）。
    fn list(&self, filter: &Value) -> Result<Vec<Value>, ContractError>;

    /// 按 id 删除一张知识卡（物理删除或软删由实现方决定，契约只约 id 语义）。
    fn delete(&self, id: &str) -> Result<(), ContractError>;
}
