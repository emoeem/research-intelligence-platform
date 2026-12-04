# Evidence Engine 模块契约

**契约版本**：1.0.0

## 职责声明

Evidence Engine 管理证据与产物引用台账（指针 + 登记时刻快照）。防丢失机制面是「压缩/驱逐不动指针」：压缩或驱逐只影响摘要形态，证据/产物正文由权威来源保存，本模块只持有指针、快照与三方哈希对账。它是证据台账与内容哈希对账的**唯一写入方**。

## 对外接口契约

```rust
pub trait Evidence: Send + Sync {
    fn record(&self, evidence: &Value) -> Result<String, ContractError>;
    fn get(&self, id: &str) -> Result<Value, ContractError>;
    fn list_by_run(&self, run_id: &str) -> Result<Vec<Value>, ContractError>;
    fn resolve(&self, id: &str) -> Result<Value, ContractError>;
}
```

方法清单：`record`、`get`、`list_by_run`、`resolve`。

## 输入 / 输出

| 方法 | 输入 | 输出 |
|---|---|---|
| `record` | 证据载荷（JSON，含 content_hash） | 证据 id |
| `get` | 证据 id | 证据载荷（JSON）或 `NotFound` |
| `list_by_run` | run id | 证据列表 |
| `resolve` | 证据 id | 可读内容（三方哈希对账后） |

## 状态与数据归属

- **唯一写入方**：本模块（证据台账 + 内容哈希对账）。
- **不拥有**：证据/产物正文（归属 evidence/artifact 既有表）。
- **当前落点**：现状错层在 `agent-engine/src/memory/evidence.rs`（L3），本契约是上移抽取目标面。

## 不负责什么

- 不负责**证据正文存储**——那是权威来源（evidence/artifact 表）的职责。
- 不负责**证据校验**——那是 Verification Engine 的职责。
- 不负责**任务/研究记忆**——那是 Memory Engine 的职责。
- 不负责**证据的语义评分**——那是 Evaluation 的职责。
