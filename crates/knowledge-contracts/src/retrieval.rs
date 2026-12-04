//! Retrieval Engine 模块契约（L1）。
//!
//! 职责：BM25 / 向量 / 混合（RRF）检索原语。现状分散在 `search-engine` /
//! `rtis-search` / `unified-search` / `context-broker/src/score.rs` 四处，
//! 本契约是其统一端口面。数据归属：**只读**，不拥有任何写入面；检索结果
//! 由各存储方提供，本模块只做命中归并与排序。

use serde_json::Value;

use crate::error::ContractError;
use crate::ContractSpec;

/// Retrieval Engine 契约版本。
pub const VERSION: &str = "1.0.0";

/// Retrieval Engine 契约元数据。
pub const CONTRACT: ContractSpec = ContractSpec {
    module: "retrieval",
    version: VERSION,
    methods: &["search", "fuse", "diversify"],
};

/// 检索端口（只读）。
pub trait Retrieval: Send + Sync {
    /// 执行检索（查询与过滤由 JSON 表达），返回命中列表（按相关度排序）。
    fn search(&self, query: &Value) -> Result<Vec<Value>, ContractError>;

    /// 多通道 RRF 归并（输入为各通道命中列表，输出融合排序）。
    fn fuse(&self, channels: &Value) -> Result<Vec<Value>, ContractError>;

    /// MMR 去冗余（`lambda` 控制相关度/多样性权衡）。
    fn diversify(&self, hits: &Value, lambda: f32) -> Result<Vec<Value>, ContractError>;
}
