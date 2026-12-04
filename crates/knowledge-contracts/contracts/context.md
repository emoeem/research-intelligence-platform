# Context Engine 模块契约

**契约版本**：1.0.0

## 职责声明

Context Engine 做有界上下文组装：四级加载（L0–L3）、预算控制、清单留痕。它从各源取候选，做选择、去重、预算扣账，并留下可解释的清单（选了哪些、为什么、花了多少）。现状落在 `context-broker` 整 crate（F1 判定其属 L2），本契约是「上移抽取」目标面。它是上下文清单的**唯一写入方**。

## 对外接口契约

```rust
pub trait Context: Send + Sync {
    fn assemble(&self, request: &Value) -> Result<Value, ContractError>;
    fn expand(&self, content_ref: &Value) -> Result<Value, ContractError>;
    fn budget_report(&self, assembled: &Value) -> Result<Value, ContractError>;
}
```

方法清单：`assemble`、`expand`、`budget_report`。

## 输入 / 输出

| 方法 | 输入 | 输出 |
|---|---|---|
| `assemble` | 装配请求（JSON，含 intent + 预算） | 装配结果（JSON，含清单） |
| `expand` | 内容引用（JSON） | 展开内容（L3 full 形态） |
| `budget_report` | 装配结果（JSON） | 预算报告（JSON） |

## 状态与数据归属

- **唯一写入方**：本模块（上下文清单 manifest）。
- **读方**：候选/内容由各源提供（Knowledge Store / Retrieval / 来源插件）。
- **当前落点**：`context-broker` 整 crate，本契约是其 L1 抽取目标面。

## 不负责什么

- 不负责**候选打分**——源只回中性候选，打分在匹配面（可归 Retrieval / Evaluation）。
- 不负责**知识卡存储**——那是 Knowledge Store 的职责。
- 不负责**工具目录**——那是 Capability Plane（Tool Registry）的职责。
- 不负责**记忆**——那是 Memory Engine 的职责。
