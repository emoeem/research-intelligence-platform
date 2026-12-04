//! Memory Engine 模块契约（L1）。
//!
//! 职责：三类工作记忆（Task / Evidence / Research）+ 完整性对账。现状错层在
//! `agent-engine/src/memory/`（L3，1,675 行，外部零引用），本契约是其上移
//! 抽取目标面。数据归属：三类记忆台账的唯一写入方是本模块；Evidence 记忆
//! 的「证据/产物正文」由权威来源保存，本模块只持有指针与摘要。

use serde_json::Value;

use crate::error::ContractError;
use crate::ContractSpec;

/// Memory Engine 契约版本。
pub const VERSION: &str = "1.0.0";

/// Memory Engine 契约元数据。
pub const CONTRACT: ContractSpec = ContractSpec {
    module: "memory",
    version: VERSION,
    methods: &[
        "append",
        "get",
        "list_by_run",
        "compress_run",
        "verify_integrity",
    ],
};

/// 记忆端口（唯一写入方：三类记忆台账）。
pub trait Memory: Send + Sync {
    /// 追加一条记忆（task/evidence/research 由 payload 的 kind 字段区分）。
    fn append(&self, entry: &Value) -> Result<String, ContractError>;

    /// 按 id 读一条记忆。
    fn get(&self, id: &str) -> Result<Value, ContractError>;

    /// 按 run 列记忆。
    fn list_by_run(&self, run_id: &str) -> Result<Vec<Value>, ContractError>;

    /// 压缩某 run 的记忆（留确定性摘要，驱逐留墓碑），返回受影响条数。
    fn compress_run(&self, run_id: &str) -> Result<usize, ContractError>;

    /// 完整性对账：所有证据/产物引用仍可解析，content_hash 校验通过。
    fn verify_integrity(&self, run_id: &str) -> Result<Value, ContractError>;
}
