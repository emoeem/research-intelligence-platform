//! Version Engine 模块契约（L1）。
//!
//! 职责：知识数据的 revision / rollback 语义。现状**完全不存在**（F1 实测
//! 知识卡表只有 `meta_version`/`schema_version` 元数据版本与 schema 版本，
//! 无 revision/rollback 语义），本契约是**新建**模块的契约，无历史实现绑定。
//! 数据归属：revision 链表的唯一写入方是本模块。

use serde_json::Value;

use crate::error::ContractError;
use crate::ContractSpec;

/// Version Engine 契约版本。
pub const VERSION: &str = "1.0.0";

/// Version Engine 契约元数据。
pub const CONTRACT: ContractSpec = ContractSpec {
    module: "version",
    version: VERSION,
    methods: &["checkpoint", "list_revisions", "rollback"],
};

/// 版本端口（唯一写入方：revision 链表）。
pub trait Version: Send + Sync {
    /// 为一个对象打一个 revision 检查点，返回 revision id。
    fn checkpoint(&self, object_id: &str, snapshot: &Value) -> Result<String, ContractError>;

    /// 列某对象的 revision 历史（新→旧）。
    fn list_revisions(&self, object_id: &str) -> Result<Vec<Value>, ContractError>;

    /// 回滚到指定 revision（保留回滚后新 revision 追加的语义由实现方决定）。
    fn rollback(&self, object_id: &str, revision_id: &str) -> Result<Value, ContractError>;
}
