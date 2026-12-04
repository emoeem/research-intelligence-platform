# Ingestion Engine 模块契约

**契约版本**：1.0.0

## 职责声明

Ingestion Engine 把外部来源条目（catalog_entry / document / skill_candidate）规范化成统一入库形态，并按 `content_sha256` 计算幂等键，再交给 Knowledge Store 落库。本模块**不持有知识卡**，只做归一化、幂等键计算与作业状态管理。

## 对外接口契约

```rust
pub trait Ingestion: Send + Sync {
    fn submit(&self, source_entry: &Value) -> Result<String, ContractError>;
    fn status(&self, job_id: &str) -> Result<IngestionStatus, ContractError>;
    fn normalize(&self, source_entry: &Value) -> Result<Value, ContractError>;
}
```

方法清单：`submit`、`status`、`normalize`。

## 输入 / 输出

| 方法 | 输入 | 输出 |
|---|---|---|
| `submit` | 来源条目（JSON，含 content_sha256） | 摄取作业 id |
| `status` | 作业 id | 作业状态（JSON，含阶段/进度/结果） |
| `normalize` | 来源条目（JSON） | 知识卡形态（JSON，不落库） |

## 状态与数据归属

- **唯一写入方**：本模块拥有「摄取作业状态」这一份数据。
- **不拥有**：归一化产生的知识卡（归属 Knowledge Store）、来源条目本体（归属各来源插件）。
- **当前落点**：现状在 `intel-db/src/ingestion.rs`（`submit_report`/`get_status` 等），本契约是其统一端口面。

## 不负责什么

- 不负责**知识卡落库**——归一化结果交给 Knowledge Store。
- 不负责**检索 / 向量化**——那是 Retrieval 的职责。
- 不负责**来源插件管理**——那是 Capability Plane（Plugin Registry）的职责。
- 不负责**知识卡表迁移**——那是存储实现的职责。
