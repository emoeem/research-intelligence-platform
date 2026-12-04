//! Context Engine 模块契约（L1）。
//!
//! 职责：有界上下文组装（四级加载 + 预算控制 + 清单留痕）。现状落在
//! `context-broker` 整 crate（F1 判定其属 L2，本契约是「上移抽取」目标面）。
//! 数据归属：上下文清单（manifest）的写入方是本模块；上下文候选/内容由各
//! 源提供，本模块只做选择、去重、预算与留痕。

use serde_json::Value;

use crate::error::ContractError;
use crate::ContractSpec;

/// Context Engine 契约版本。
pub const VERSION: &str = "1.0.0";

/// Context Engine 契约元数据。
pub const CONTRACT: ContractSpec = ContractSpec {
    module: "context",
    version: VERSION,
    methods: &["assemble", "expand", "budget_report"],
};

/// 上下文装配端口。
pub trait Context: Send + Sync {
    /// 装配有界上下文（候选选择 + 去重 + 预算扣账 + 清单留痕）。
    fn assemble(&self, request: &Value) -> Result<Value, ContractError>;

    /// 按引用展开内容（L3 full 形态）。
    fn expand(&self, content_ref: &Value) -> Result<Value, ContractError>;

    /// 返回预算报告（选择了什么、为什么、花了多少）。
    fn budget_report(&self, assembled: &Value) -> Result<Value, ContractError>;
}
