# Retrieval Engine 模块契约

**契约版本**：1.0.0

## 职责声明

Retrieval Engine 提供 BM25 / 向量 / 混合（RRF）检索原语，以及 MMR 去冗余。它是**只读**模块，不拥有任何写入面；检索结果由各存储方提供，本模块只做命中归并、融合与排序。现状分散在 `search-engine` / `rtis-search` / `unified-search` / `context-broker/src/score.rs` 四处，本契约是统一端口面。

## 对外接口契约

```rust
pub trait Retrieval: Send + Sync {
    fn search(&self, query: &Value) -> Result<Vec<Value>, ContractError>;
    fn fuse(&self, channels: &Value) -> Result<Vec<Value>, ContractError>;
    fn diversify(&self, hits: &Value, lambda: f32) -> Result<Vec<Value>, ContractError>;
}
```

方法清单：`search`、`fuse`、`diversify`。

## 输入 / 输出

| 方法 | 输入 | 输出 |
|---|---|---|
| `search` | 查询 + 过滤（JSON） | 命中列表（按相关度排序） |
| `fuse` | 多通道命中列表（JSON） | 融合排序列表 |
| `diversify` | 命中列表 + `lambda` | 去冗余后的列表 |

## 状态与数据归属

- **唯一写入方**：无（只读模块）。
- **数据来源**：各存储方（Knowledge Store / Entity & Relation / 来源插件）。
- **当前落点**：分散四处，本契约统一。

## 不负责什么

- 不负责**索引构建**——那是各存储实现方的职责。
- 不负责**向量化**——那是 Ingestion / embedding worker 的职责。
- 不负责**上下文装配**——那是 Context Engine 的职责。
- 不负责**检索质量评分**——那是 Evaluation 的职责。
