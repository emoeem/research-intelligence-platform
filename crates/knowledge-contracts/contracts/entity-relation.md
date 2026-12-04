# Entity & Relation 模块契约

**契约版本**：1.0.0

## 职责声明

Entity & Relation 管理跨来源知识实体引用（`ker-` 前缀）与实体间关系边（`krel-` 前缀）。它只承载「实体身份」与「关系边」，事实仍由各自权威来源保存。它是实体引用与关系边的**唯一写入方**。

## 对外接口契约

```rust
pub trait EntityRelation: Send + Sync {
    fn register_entity(&self, entity: &Value) -> Result<String, ContractError>;
    fn add_relation(&self, relation: &Value) -> Result<String, ContractError>;
    fn list_relations(&self, entity_ref_id: &str) -> Result<Vec<Value>, ContractError>;
    fn resolve_entity(&self, entity_key: &Value) -> Result<Value, ContractError>;
}
```

方法清单：`register_entity`、`add_relation`、`list_relations`、`resolve_entity`。

## 输入 / 输出

| 方法 | 输入 | 输出 |
|---|---|---|
| `register_entity` | 实体引用载荷（JSON） | 实体引用 id（`ker-` 前缀） |
| `add_relation` | 关系载荷（JSON） | 关系 id（`krel-` 前缀） |
| `list_relations` | 实体引用 id | 关系边列表 |
| `resolve_entity` | 规范化实体键（JSON） | 实体载荷或 `NotFound` |

## 状态与数据归属

- **唯一写入方**：本模块（实体引用表 + 关系边表）。
- **不拥有**：实体背后的事实正文（归属权威来源）。
- **当前落点**：现状在 `intel-db/src/knowledge_graph.rs`（`register_entity_ref`/`add_entity_relation` 等，PG 情报核）。

## 不负责什么

- 不负责**候选边投射 / 审核**——那是 Knowledge Graph 的职责。
- 不负责**STIX 导出**——那是 Knowledge Graph 的职责。
- 不负责**事实正文存储**——那是权威来源的职责。
- 不负责**实体语义相似合并**——只登记，不自动合并。
