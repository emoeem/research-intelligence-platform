# Knowledge Graph 模块契约

**契约版本**：1.0.0

## 职责声明

Knowledge Graph 负责实体关系图上的**候选边投射、候选边审核与 STIX 对象导出**。它与 Entity & Relation 分工明确：Entity & Relation 负责实体/关系的登记写入，Knowledge Graph 负责候选边（near-duplicate / 语义相似）与审核（只产候选、不自动合并），以及已批准对象的导出。它是候选边与审核日志的**唯一写入方**。

## 对外接口契约

```rust
pub trait KnowledgeGraph: Send + Sync {
    fn project_candidates(&self, workspace_id: &str) -> Result<Vec<Value>, ContractError>;
    fn review_candidate(&self, candidate_id: &str, decision: &Value) -> Result<(), ContractError>;
    fn export_stix(&self, filter: &Value) -> Result<Vec<Value>, ContractError>;
}
```

方法清单：`project_candidates`、`review_candidate`、`export_stix`。

## 输入 / 输出

| 方法 | 输入 | 输出 |
|---|---|---|
| `project_candidates` | workspace id | 候选边列表 |
| `review_candidate` | 候选边 id + 决策（JSON） | 空（写审核日志） |
| `export_stix` | 过滤谓词（JSON） | 已批准 STIX 对象列表 |

## 状态与数据归属

- **唯一写入方**：本模块（候选边表 + 审核日志表）。
- **读方**：已批准实体/关系边归属 Entity & Relation，本模块只读引用。
- **当前落点**：现状在 `intel-db/src/knowledge_graph.rs`（`project_stix_relationship_candidates`/`decide_relation`/`export_approved_stix_objects`）。

## 不负责什么

- 不负责**实体/关系登记写入**——那是 Entity & Relation 的职责。
- 不负责**知识卡创建**——那是 Knowledge Store 的职责。
- 不负责**语义相似合并执行**——只产候选边，合并不自动发生。
- 不负责**关系事实的权威来源**——事实仍由来源保存。
