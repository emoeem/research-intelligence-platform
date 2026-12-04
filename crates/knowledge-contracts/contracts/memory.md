# Memory Engine 模块契约

**契约版本**：1.0.0

## 职责声明

Memory Engine 管理三类工作记忆（Task / Evidence / Research）与完整性对账。压缩/驱逐留确定性摘要与墓碑行，证据/产物正文由权威来源保存，本模块只持有指针与摘要。现状错层在 `agent-engine/src/memory/`（L3，1,675 行，外部零引用），本契约是上移抽取目标面。它是三类记忆台账的**唯一写入方**。

## 对外接口契约

```rust
pub trait Memory: Send + Sync {
    fn append(&self, entry: &Value) -> Result<String, ContractError>;
    fn get(&self, id: &str) -> Result<Value, ContractError>;
    fn list_by_run(&self, run_id: &str) -> Result<Vec<Value>, ContractError>;
    fn compress_run(&self, run_id: &str) -> Result<usize, ContractError>;
    fn verify_integrity(&self, run_id: &str) -> Result<Value, ContractError>;
}
```

方法清单：`append`、`get`、`list_by_run`、`compress_run`、`verify_integrity`。

## 输入 / 输出

| 方法 | 输入 | 输出 |
|---|---|---|
| `append` | 记忆条目（JSON，kind=task/evidence/research） | 记忆 id |
| `get` | 记忆 id | 记忆载荷（JSON）或 `NotFound` |
| `list_by_run` | run id | 记忆列表 |
| `compress_run` | run id | 受影响条数 |
| `verify_integrity` | run id | 对账报告（JSON） |

## 状态与数据归属

- **唯一写入方**：本模块（三类记忆台账）。
- **不拥有**：证据/产物正文（归属权威来源，本模块只持指针）。
- **当前落点**：`agent-engine/src/memory/`（L3），本契约是上移抽取目标面。

## 不负责什么

- 不负责**证据正文存储**——那是权威来源 + Evidence Engine 台账的职责。
- 不负责**Agent 规划 / 执行**——那是 Intelligence & Orchestration 层的职责。
- 不负责**知识卡 / 实体关系**——那是 Knowledge Store / Entity & Relation 的职责。
- 不负责**revision / rollback**——那是 Version 的职责。
