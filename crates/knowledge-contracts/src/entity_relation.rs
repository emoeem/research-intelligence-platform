//! Entity & Relation 模块契约（L1）。
//!
//! 职责：管理跨来源知识实体引用（`ker-` 前缀）与实体间关系（`krel-` 前缀），
//! 事实仍由各自权威来源保存，本模块只承载「实体身份」与「关系边」两份数据。
//! 写入面：实体引用与关系边的唯一写入方是本模块（实现方为 future
//! `knowledge-graph`，现状落在 `intel-db/src/knowledge_graph.rs`）。

use serde_json::Value;

use crate::error::ContractError;
use crate::ContractSpec;

/// Entity & Relation 契约版本。
pub const VERSION: &str = "1.0.0";

/// Entity & Relation 契约元数据。
pub const CONTRACT: ContractSpec = ContractSpec {
    module: "entity-relation",
    version: VERSION,
    methods: &[
        "register_entity",
        "add_relation",
        "list_relations",
        "resolve_entity",
    ],
};

/// 实体与关系写入端口（唯一写入方：实体引用 + 关系边）。
pub trait EntityRelation: Send + Sync {
    /// 登记一个跨来源实体引用，返回实体引用 id（`ker-` 前缀）。
    fn register_entity(&self, entity: &Value) -> Result<String, ContractError>;

    /// 在两个实体（或实体与事实来源）之间加一条关系边，返回关系 id（`krel-`）。
    fn add_relation(&self, relation: &Value) -> Result<String, ContractError>;

    /// 列某实体的关系边（出边/入边由谓词决定）。
    fn list_relations(&self, entity_ref_id: &str) -> Result<Vec<Value>, ContractError>;

    /// 按规范化键解析实体引用（命中返回实体，未命中返回 NotFound）。
    fn resolve_entity(&self, entity_key: &Value) -> Result<Value, ContractError>;
}
