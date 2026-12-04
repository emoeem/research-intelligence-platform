//! Evidence Engine 模块契约（L1）。
//!
//! 职责：管理证据与产物引用台账（指针 + 登记时刻快照），防丢失机制面是
//! 「压缩/驱逐不动指针」。现状错层在 `agent-engine/src/memory/evidence.rs`
//! （L3），本契约是其上移抽取的目标面。数据归属：证据台账与内容哈希对账
//! 的唯一写入方是本模块；事实正文由权威来源（evidence/artifact 既有表）保存，
//! 本模块只持有指针与快照。

use serde_json::Value;

use crate::error::ContractError;
use crate::ContractSpec;

/// Evidence Engine 契约版本。
pub const VERSION: &str = "1.0.0";

/// Evidence Engine 契约元数据。
pub const CONTRACT: ContractSpec = ContractSpec {
    module: "evidence",
    version: VERSION,
    methods: &["record", "get", "list_by_run", "resolve"],
};

/// 证据台账端口（唯一写入方：证据指针 + 登记快照）。
pub trait Evidence: Send + Sync {
    /// 登记一条证据，返回证据 id。
    fn record(&self, evidence: &Value) -> Result<String, ContractError>;

    /// 按 id 读一条证据。
    fn get(&self, id: &str) -> Result<Value, ContractError>;

    /// 按 run 列证据。
    fn list_by_run(&self, run_id: &str) -> Result<Vec<Value>, ContractError>;

    /// 解析证据引用为可读内容（三方哈希对账由实现方完成）。
    fn resolve(&self, id: &str) -> Result<Value, ContractError>;
}
