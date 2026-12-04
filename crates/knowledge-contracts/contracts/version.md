# Version Engine 模块契约

**契约版本**：1.0.0

## 职责声明

Version Engine 提供知识数据的 revision / rollback 语义。现状**完全不存在**（F1 实测知识卡表只有 `meta_version`/`schema_version` 元数据/schema 版本，无 revision/rollback），本契约是**新建**模块的契约，无历史实现绑定。它是 revision 链表的**唯一写入方**。

## 对外接口契约

```rust
pub trait Version: Send + Sync {
    fn checkpoint(&self, object_id: &str, snapshot: &Value) -> Result<String, ContractError>;
    fn list_revisions(&self, object_id: &str) -> Result<Vec<Value>, ContractError>;
    fn rollback(&self, object_id: &str, revision_id: &str) -> Result<Value, ContractError>;
}
```

方法清单：`checkpoint`、`list_revisions`、`rollback`。

## 输入 / 输出

| 方法 | 输入 | 输出 |
|---|---|---|
| `checkpoint` | 对象 id + 快照（JSON） | revision id |
| `list_revisions` | 对象 id | revision 历史（新→旧） |
| `rollback` | 对象 id + revision id | 回滚后的对象载荷 |

## 状态与数据归属

- **唯一写入方**：本模块（revision 链表）。
- **读方**：任何需要历史/回滚的模块（Knowledge Store 变更评审、审计）。
- **当前落点**：不存在，需新建。

## 不负责什么

- 不负责**schema 版本迁移**——那是存储实现 / migration 的职责。
- 不负责**知识卡内容本身**——那是 Knowledge Store 的职责。
- 不负责**变更评审流程**——那由评审流程（非本模块）承担，本模块只记录版本。
- 不负责**元数据版本（meta_version）语义**——那是既有 schema 列，非 revision。
