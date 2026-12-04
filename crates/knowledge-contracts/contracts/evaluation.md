# Evaluation Engine 模块契约

**契约版本**：1.0.0

## 职责声明

Evaluation Engine 做知识/检索质量评估与评分：按权重打分、按阈值归为质量等级（A/B/C/D）、多维分解评估。现状分散在 `quality-engine` / `research-engine::capabilities::evaluator` / `context-broker/src/intent.rs` 三处，本契约是其统一端口面。它是评估结果的**唯一写入方**。

## 对外接口契约

```rust
pub trait Evaluation: Send + Sync {
    fn score(&self, input: &Value, weights: &Value) -> Result<Value, ContractError>;
    fn grade(&self, score: &Value) -> Result<Value, ContractError>;
    fn evaluate_dimensions(&self, input: &Value) -> Result<Value, ContractError>;
}
```

方法清单：`score`、`grade`、`evaluate_dimensions`。

## 输入 / 输出

| 方法 | 输入 | 输出 |
|---|---|---|
| `score` | 输入 + 权重（JSON） | 数值分数 + 维度分解（JSON） |
| `grade` | 分数（JSON） | 质量等级（A/B/C/D，JSON） |
| `evaluate_dimensions` | 输入（JSON） | 多维评分（JSON，按 coverage 维度） |

## 状态与数据归属

- **唯一写入方**：本模块（评估结果）。
- **读方**：被评估对象由其它模块提供（只读引用）。
- **当前落点**：分散三处，本契约统一。

## 不负责什么

- 不负责**被评估对象的存储**——那是 Knowledge Store / Retrieval 的职责。
- 不负责**检索执行**——那是 Retrieval 的职责。
- 不负责**证据校验**——那是 Verification Engine 的职责。
- 不负责**评估的调度/编排**——那是 Intelligence & Orchestration 层的职责。
