# 03 · 数据不丢失、不改变语义（a3）

> 契约版本：1.0.0 · 验收条件 a3「数据不丢失、不改变语义」· 迁移在副本库验证一次

## 一、结论

本期唯一涉及数据库的交付是 F3 的 035/036 迁移，**全是新增表 + 新增触发器，无任何 ALTER 既有表、无任何数据迁移**。已在 `migrations/platform.db` 的副本库上实测：**迁移跑通 → 触发器功能生效 → 回滚干净 → 既有表零受损**。

## 二、迁移性质

| 文件 | 内容 | 对既有表 |
|---|---|---|
| `035_registry_entry.sql` | 新增 `registry_entry` / `registry_entry_ext` / `registry_entry_rollout` / `registry_contract_test` 四表 + 6 索引 | 零 ALTER |
| `036_registry_audit_hooks.sql` | 新增 3 个 TRIGGER（`trg_registry_entry_insert` / `trg_registry_entry_update` / `trg_tool_version_insert`）写 `audit_event` | 零 ALTER |

回滚（迁移文件头注已声明）= `DROP TABLE` + `DROP TRIGGER`，无数据风险。

## 三、副本库实测证据（`migrations/platform.db` → 副本）

前置：副本 `PRAGMA user_version = 34`，`schema_version` 最大版本 34，`audit_event` / `tool_version` 表已存在。

```
应用 035  →  exit 0
应用 036  →  exit 0
```

迁移后新对象全部建立：

```
registry_contract_test      table
registry_entry              table
registry_entry_ext          table
registry_entry_rollout      table
trg_registry_entry_insert   trigger
trg_registry_entry_update   trigger
trg_tool_version_insert     trigger
（+ 6 个 ix_registry_* 索引）
```

**触发器功能验证**（INSERT registry_entry 应留审计）：

```
audit_event 迁移前计数 = 1
INSERT INTO registry_entry (...) → exit 0
audit_event 计数 = 2   ← 触发器自动 +1
新增审计行 = registry.register | registry_entry | test-entry-1 | trigger:registry_entry
```

**回滚验证**：

```
DROP TRIGGER ×3 + DROP TABLE ×4 → exit 0
回滚后 registry% / trg_registry% / trg_tool_version% 计数 = 0   ← 新对象全消失
audit_event 表仍在（既有表，不受回滚影响）
tool_version 表仍在（既有表，零受损）
```

## 四、判据

- **数据不丢失**：迁移不改既有表、不动既有行；回滚只删本迁移新增对象，既有 `audit_event` / `tool_version` / `schema_version` 等表原样保留（副本实测）。
- **语义不改变**：035 的 `authority` 列区分事实源归属（`registry_entry` = 唯一源 / `external` = 只存 locator 不复制业务字段），遵循「禁止第二套事实体系」硬约束；036 的触发器只追加审计行，不改动任何被触发表的数据。
