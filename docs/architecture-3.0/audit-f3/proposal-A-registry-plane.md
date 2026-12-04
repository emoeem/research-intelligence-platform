# F3 · L2 Capability Plane 统一注册机制 —— 方案（定稿稿 A）

- 需求：REQ-2026-001 / 功能点 p3（F3）
- 卡片：t-076c1b5d · 分支 `task/REQ-2026-001-03-076c1b5d` · 基线 main @ 2ab9003c
- 作者：架构师 · 2026-12-04
- 上游：F1 交付物 `docs/architecture-3.0/audit-f1/`（已验收通过）+ lead 裁决 rc-e57380
- 本稿定位：**定稿稿（A）**，配套稿件 B 见 `proposal-B-files-first.md`（纯文件注册，不进 DB）

---

## 0. 一句话结论

L2 Capability Plane 现在**不是一个平面**：九类注册项里，tool/plugin 有完整的表 + 事务 + 校验，skill/workflow 只有裸表没有注册语义，mcp_gateway/connector/parser/model_provider/evaluator **连承载物都没有**（前两者的名字在全仓 grep 零命中）。本方案的做法是加**一张注册面表 + 一份可序列化注册契约 + 一条 CLI 通道**，让九类在同一公共模型下表达，而各类的业务字段仍然留在自己的原表里 —— 不复制、不搬家、不建第二套事实体系。

---

## 1. 现状与改动边界

### 1.1 九类注册项的真实现状（实测，2026-12-04）

| # | 注册项 | 承载物 | 公共元数据 | 版本规则 | 能力发现 | 启停 | 灰度 | 鉴权 | 审计 |
|---|---|---|---|---|---|---|---|---|---|
| 1 | Tool Registry | `tool` + `tool_version` 两表；`manifests/tools/` 51 唯一 id | 有（lifecycle 五态/governance 四态/permission_level） | semver + `check_version_comparable` 严判 | `rp-tool list`/`discover()` | `lifecycle` | **无** | `permission_level` T0/T1/T2 | **无** |
| 2 | Plugin Registry | `plugin`（PK 复合）+ `plugin_capability`；`manifests/plugins/catalog.json` | 有（state 十二态/trust_level 四态/governance） | semver + `lock_sha256` 钉版本 | `rp-plugin` | `state`/`is_active` | **无** | `trust_level` official/community/local/remote | 有（`plugin_actions` 12 词形 → audit-engine） |
| 3 | Skill Registry | `skill` 单表 125 行 | **无**（只有 lifecycle DRAFT/ACTIVE/DEPRECATED/SPLIT + enabled 0/1） | 有 `version` 列但无校验 | 无 CLI | `enabled` | **无** | 无 | 无 |
| 4 | MCP Gateway | `crates/mcp-server`（rmcp）+ `RP_MCP_TOKEN` | 部分（`TOOL_LIST_COLUMNS` 十二列投影） | 跟随 tool | `tools/list` | 无 | **无** | `RP_MCP_TOKEN` fail-closed | 无 |
| 5 | Connector Hub | **不存在**（`connector` 命中全是 TLS 语义） | — | — | — | — | — | — | — |
| 6 | Parser Registry | `intel-db::parser` 的 `DocumentParser`/`OCRProvider` trait；`document-router` 的 `REQUIRED` 九元组 | **无** | 无 | `RouterManifests::from_dirs` 只收 .json | 无 | **无** | 无 | 无 |
| 7 | Model Provider | `agent-engine::ChatProvider` trait + `pins.model_provider` **自由字符串** | **无** | 无 | 无 | 无 | **无** | 无 | 无 |
| 8 | Workflow Registry | `workflow`（13 行，RTIS 方法层）+ `workflow_definition`（版本化，PK(workflow_id,version)） | 部分（`compat` 列） | `version>=1` 存储侧自增，**非 semver** | `rp-workflow` | 无 | **无** | 无 | 部分（`rp-workflow` 有 3 处 Emit） |
| 9 | Evaluator Registry | `research-engine::capabilities::evaluator` 单一实现 | **无** | 无 | 无 | 无 | **无** | 无 | 无 |

**三条从表里直接读出来的结论**：

1. **「启停与灰度」九类全空白**。全仓 grep `灰度|canary|CANARY|流量切分` 零命中；出现「权重」的地方只有 context-broker 打分、domain 质量分、resource-engine 相关性打分，都与注册项无关。这是 a1 里唯一的**纯新建**项。
2. **「审计」只有 plugin 一类有**（且落在 `plugin-runtime` 而非 `plugin-registry`）。tool 类实测：`rp-tool register` 完整跑通（校验→版本比对→体检→事务落库→current/superseded 切换）后，`audit_event` 计数 **1 → 1 不变**。
3. **「能力发现」三套互不兼容的写法**：tool 走 DB 查询（`discover()` 带 `WHERE source_system='tool-registry'`）、plugin 走文件 catalog、document-router 走编译期常量九元组。

### 1.2 改动边界（本卡做什么、不做什么）

**做**：
- 新增 `registry_entry` 注册面（四张新表，追加式迁移 035）
- 新增 `schemas/registry-entry/v1.json` 可序列化注册契约（含九类 `oneOf` 扩展字段白名单）
- 新增 `schemas/mcp-gateway/gateway-contract-v1.json`、`schemas/connector-hub/connector-contract-v1.json`（a5）
- 新增 `crates/registry-plane`（新 crate，**只依赖 database + domain + audit-engine + serde_json**，不依赖任何业务 crate）
- 新增 `rp-registry` CLI（register / list / get / rollout / audit / reconcile / contract-test / export）
- `audit-engine::plugin_actions` 旁边加 `registry_actions` 词形常量块
- 一个真实样例走通 a3（新增 Model Provider 注册项，内核 crate 零改动）

**不做**（明确划出去，避免范围膨胀）：
- 不把 tool/plugin/skill/workflow 的业务字段搬进 `registry_entry`（那是第二套事实体系，违反 AGENTS.md）
- 不改 `tool`/`plugin`/`skill`/`workflow` 表的任何列
- 不实现 MCP Gateway / Connector Hub 的运行时（只定契约 + 给实现边界；运行时是 F5/F6 的事）
- 不做灰度流量切分的运行时执行器（只定义 stage/percent 的语义与存储；执行点留给调用方，见 §7.2）
- 不拆 `intel-db`（V-01 是 F2 的前置，本卡不碰）

### 1.3 与既有分层的关系

沿用 F1 建立的带名称写法（`docs/rip3/RIP3-ARCHITECTURE-UPGRADE-PLAN.md:441-443` 的 L0–L3 是 Context Broker 的 Token 预算分层，与本期无关）：

```
L1 Knowledge Plane   ── intel-db / rtis-search / unified-search
L2 Capability Plane  ── 本卡：registry-plane + tool/plugin/workflow/parser/model_provider/evaluator/mcp/connector
L3 Intelligence Plane ── agent-engine / research-engine / workflow-engine / verification-engine
L4 Domain Plane      ── domain / report-engine
```

`registry-plane` 刻意放在 **L2 的最底层**：它只依赖 `database` + `domain` + `audit-engine`，**不允许**依赖 tool-registry / plugin-registry / mcp-server。依赖方向是「各注册项的 owner crate → registry-plane」，反过来不行。这条是 F4 要的依赖方向约束，本卡先把它做进 Cargo.toml。

---

## 2. 数据模型与迁移

### 2.1 为什么是「注册面表 + owner 原表」双轨（authority 设计）

九类里有两类完全不同的事实源归属：

- **tool / plugin / skill / workflow 已有自己的表**，且它们的表结构里已经塞满了业务字段（input_schema、manifest_json、lock_sha256、definition_json…）。把这些搬进统一表 = 复制 + 双写 + 漂移。
- **mcp_gateway / connector / parser / model_provider / evaluator 没有表**，甚至没有承载物。它们需要一个地方落脚。

所以 `registry_entry.authority` 只有两个值：

- `authority='external'`：该类已有原表。本表只存**注册元数据 + locator**（`contract_ref` 指向原表定位键，如 `tool:schema_version=1|tool_id=rip.doc.parse`）。业务字段一律禁止复制进来。一致性由 `rp-registry reconcile` 校验（原表有、注册面无 → 报 `MISSING_ENTRY`；注册面有、原表无 → 报 `DANGLING_ENTRY`）。
- `authority='registry_entry'`：该类无原表。本表是唯一事实源，扩展字段走 `registry_entry_ext`。

**这条设计直接回应 PRD 风险表的「假模块化：注册表变成新的耦合点」**：注册表不持有业务真相，它只持有「有哪些东西、什么状态、能不能被调用、谁批准过」。业务真相永远在 owner crate 手里。

### 2.2 迁移 035（完整 SQL 已写出）

见 `docs/architecture-3.0/audit-f3/proposals/035_registry_entry.sql`。要点：

- **纯追加**：四张新表 `registry_entry` / `registry_entry_ext` / `registry_entry_rollout` / `registry_contract_test` + 六个索引。**零 ALTER、零既有表改动**（`crates/database/src/migrate.rs:110` 的 `guard_alter_add_columns` 不会被触发）。
- 文件名前缀 `035` = `PRAGMA user_version`（现网 034），必须单调递增。
- 头注含回滚配方（§4.6）。
- 所有枚举列都带 CHECK，且词表**抄既有表**而非新造：`lifecycle` 六态是 `tool.lifecycle` 五态 + 新增 `RETIRED`；`governance` 四态与 `tool`/`plugin`/`skill` 完全一致；`trust_level` 五态 = `plugin.trust_level` 四态 + `audited`；`permission_level` 直接是 `T0/T1/T2`。

**为什么 `lifecycle` 加了 `RETIRED`**：`tool.lifecycle` 的 `DEPRECATED` 语义是「还能用但别新建」，而「下线」（a4 明确列出的三种变更之一）需要一个终态。两者混用会让「下线」变成不可判定的状态。`RETIRED` 是不可逆终态，进入后 `rollout_stage` 强制 `retired`。

### 2.3 PG 侧

本期**只做 SQLite**。理由：九类注册项的运行时读取方（`rp-tool`/`rp-plugin`/`rp-workflow`/`rp-registry`）**全部走 SQLite**；PG 侧现有表（`knowledge_cards` 等）属 L1 Knowledge Plane，F3 不在其内。PG 迁移待 F5 引入 Connector Hub 的跨实例注册时再补 —— 在 §9 备选方案里写明触发条件。

---

## 3. 接口契约

### 3.1 注册契约 schema（`schemas/registry-entry/v1.json`）

照抄本仓既有风格（`schemas/tool-manifest/v1.json`、`schemas/research-capability/*.json`）：

- `$schema` draft/2020-12，`$id: research-platform/schemas/registry-entry/v1.json`
- 顶层 `additionalProperties: false`，长 `description` 写明「结构合法 ≠ 可登记：公共字段的语义一致性由 registry-plane 的契约测试校验，不属于本 Schema 职责」
- `required: [schema_version, kind, entry_key, version, contract_version, authority, lifecycle, governance, trust_level, permission_level, owner_crate, contract_ref]`
- `kind` 九枚举
- `entry_key` pattern `^[a-z][a-z0-9_-]*(\.[a-z][a-z0-9_-]*)*$`，maxLength 128（**沿用 `tool-manifest` 的 id pattern，但去掉「必须两段以上」的强制**，因为 skill 的 `active-scan`、workflow 的 `WF-00` 是单段/大写）
- `version` / `contract_version` pattern `^[0-9]+\.[0-9]+\.[0-9]+$`
- `source_system` 必填（对齐 `tool`/`plugin` 表的既有列，用于 reconcile 区分事实源）
- 九类的扩展字段用 `if/then` + `kind` 分支收窄（**不用 `oneOf`**，因为 `oneOf` 会让「kind=tool 但带 parser 字段」报成「不匹配任何分支」，错误信息不可读；`if/then` 能直接报「kind=tool 不允许字段 x」）

### 3.2 注册项命名与版本规则（a1 第四条）

| 维度 | 规则 | 依据 |
|---|---|---|
| entry_key | 三段式 `domain.name[.subname]`，小写 `[a-z0-9_-]`，段间 `.`，长度 1–128 | 复用 `schemas/tool-manifest/v1.json` 的 id pattern |
| 例外 | skill 允许单段小写连字符（`active-scan`）；workflow **不套用本 pattern**，用 `WF-\d{2}` 保留既有 13 行 | 现网实测 |
| version | 严格 semver `X.Y.Z`，**必须严格大于同 (kind, entry_key) 的既有所有版本** | 复用 `tool-registry::check_version_comparable` 的语义与错误文案 |
| contract_version | 该注册项**遵守的契约版本**，与自身 version 解耦。新增能力只升 version；公共模型变更才升 contract_version | 本方案新增 |
| 唯一性 | `UNIQUE(kind, entry_key, version)`；同一 (kind, entry_key) 同时只有一行 `rollout_stage='on'` | §2.2 |

**降级/重发怎么办**：`check_version_comparable` 现在直接拒绝 downgrade。方案保留该行为（对 tool），但对所有类统一为「拒绝 downgrade，需要重发时用 `supersedes` 指向前一版并升 patch」——不给「同版本覆盖」的口子，因为覆盖会让审计流水失去可比性。

### 3.3 能力发现方式（a1 第三条）

三层，各层职责不重叠：

1. **静态清单层**：`manifests/tools/`、`manifests/plugins/catalog.json`、`manifests/capabilities/host-catalog-seed.json` —— 仓库原生、可 diff、不入库。**这是新增能力的唯一提交点**。
2. **注册面层**：`registry_entry` 表 + `rp-registry list/get`。回答「已登记的有哪些、什么状态、能不能调」。
3. **运行时探测层**：`CapabilityProvider::probe/list`（`crates/tool-engine/src/capability.rs:836`）+ `Registry::probe_health`。回答「宿主上现在真的有吗」。

**关键决定：不复用 `CapabilityProvider` 词表作为注册模型，但复用它的状态词。** 理由：`CapabilityProvider` 的语义是「**宿主环境事实**」（只读、不注册、不承载 schema），而注册项的语义是「**声明的意图 + 生命周期**」。两者混用会让 `CapabilityStatus::Missing`（宿主没有）和 `lifecycle=DISABLED`（有人关了）无法区分 —— 这是 F1 里 V-07「health_state 脏值」同类的坑。方案复用 `ProbeLevel`/`Freshness`/`StaleReason` 三个词表用于**健康面**，注册面另立 `lifecycle`。

### 3.4 调用方鉴权方式（a1 第五条）

现有三套，方案统一成一个**二维判定**，不新造机制：

| 维度 | 取值 | 来源 |
|---|---|---|
| 权限档 | `T0` / `T1` / `T2` | `tool.permission_level` 既有列 |
| 信任档 | `official` / `audited` / `registered` / `local` / `untrusted` | `plugin.trust_level` 四态 + `tool-engine::policy::TrustLevel` 三态，合并去重 |

判定规则（写进 `registry-plane` 的纯函数，可单测）：

```
可调用 ⇔ lifecycle ∈ {ENABLED} ∧ governance = ACTIVE ∧ rollout_stage ∈ {on, canary}
        ∧ 调用方持有的 token 覆盖 (permission_level, trust_level)
```

- `MCP Gateway` 的 token 现在是 `RP_MCP_TOKEN` 单值 fail-closed（`crates/mcp-server/src/lib.rs`）。方案**不改它**，只在契约里声明「token 覆盖的 (permission_level, trust_level) 上界由部署方给定，缺省 T0+registered」。
- **不发明 MCP 标准外的认证字段**（既有纪律：旧 `_meta.rp.auth` 已退役）。

### 3.5 接口定义与实现分文件（a5 的「内部实现可替换」）

a5 要求「接口定义与实现分文件，替换实现不改契约」。本仓已有成熟做法：`schemas/research-capability/*.json` 就是「契约优先、实现后置」的样板。方案照做：

```
schemas/mcp-gateway/gateway-contract-v1.json     ← 契约（JSON Schema，可序列化）
schemas/connector-hub/connector-contract-v1.json ← 契约
crates/mcp-server/src/                            ← 实现（现有 rmcp 服务面）
crates/registry-plane/src/connector/mod.rs        ← 实现（本期只出 trait + 假实现）
```

契约内容见 §8。

---

## 4. 失败与回滚

### 4.1 注册失败的处理分层

`Registry::register` 现有六步（`crates/tool-registry/src/lib.rs:78`）：`validate_static → secrets → check_version_comparable → probe_manifest → store::register → apply_health`。

**前四步都是纯校验，不写库**。第五步 `store::register` 是单事务（`pool.with_tx`）。第六步 `apply_health` 在事务外 —— 这是既有代码的一个真实弱点：**第五步成功、第六步 panic 会留下 `lifecycle='VALIDATED'` 但 `health_state=NULL` 的行**。

方案的处理：`registry-plane` 的 register 把「注册面写入」和「owner 表写入」放在**同一个事务**里，并在事务末尾追加 `audit-engine::AuditEngine::emit`（§5.2 说明为什么审计可以在同事务）。`apply_health` 保持事务外（它是探测结果，不是注册事实），失败只降 health，不影响注册。

### 4.2 审计写入失败不得导致注册失败

`audit-engine` 已明确这条纪律（旁路注释原文：「任何模块故障不得因审计写入失败而失败」），并给了 `emit_best_effort` + 1024 容量缓冲 + `flush()` 重试。

**方案取舍**：注册路径用 `emit`（同事务，失败则整体回滚），**不用** `emit_best_effort`。理由：a4 的验收原话是「注册项的变更（新增、升级、下线）**产生可审计记录**」。如果审计可以 best-effort 丢，那 a4 就是「尽力而为地产生记录」，验收无法判定。用 `emit` + 同事务，语义变成「要么改成功且留痕，要么不改」——这才是可判定的。

代价：审计表写满/锁死会阻塞注册。接受这个代价，因为注册是低频人工操作（不是热路径）。

### 4.3 迁移失败

`database::migrate` 已有 `BEGIN`/`user_version` 校验/`DbError::MigrationVersionMismatch`。035 是纯追加 DDL，失败即整条 `execute_batch` 回滚。**回滚后 `user_version` 仍是 034**，重启可重试。

### 4.4 灰度回滚

`registry_entry_rollout` 是 append-only。回滚 = 插入一条 `stage='retired'` 或回到 `stage='off'` 的新行（`revoked_at` 标记被撤销的那行）。**不 DELETE、不 UPDATE 历史行**。

### 4.5 一致性回滚

`rp-registry reconcile` 是只读检查，它发现 `DANGLING_ENTRY`（注册面有、owner 原表无）时**不改数据**，只报 exits=1。修复动作由人执行（`rp-registry retire --entry X`）。

### 4.6 全量回滚配方

```sql
-- 1. 先导出快照（回滚后用于人工比对，不自动回灌）
--    rp-registry export --db migrations/platform.db --format=json > registry-snapshot.json
DROP INDEX IF EXISTS ix_registry_contract_test_entry;
DROP TABLE IF EXISTS registry_contract_test;
DROP INDEX IF EXISTS ix_registry_rollout_entry;
DROP TABLE IF EXISTS registry_entry_rollout;
DROP TABLE IF EXISTS registry_entry_ext;
DROP INDEX IF EXISTS ix_registry_entry_key;
DROP INDEX IF EXISTS ix_registry_entry_rollout;
DROP INDEX IF EXISTS ix_registry_entry_updated;
DROP INDEX IF EXISTS ix_registry_entry_kind_lifecycle;
DROP TABLE IF EXISTS registry_entry;
PRAGMA user_version = 34;
```

全量回滚**不影响** tool/plugin/skill/workflow 的任何既有数据（因为一条都没改）。这也正是 authority 双轨设计换来的能力。

---

## 5. 并发与一致性

### 5.1 并发写

- SQLite 侧：`Pool::with_tx` 已是 `BEGIN IMMEDIATE`，写写串行。`rp-registry register` 的整个「读版本 → 判比较 → 写注册面 → 写 owner 表 → 写审计」必须在一个 `with_tx` 内。
- **`check_version_comparable` 现在是「先读全部版本、再比较」**，在事务外读。方案要求挪进事务内，否则两个并发 register 同版本都能通过比较（TOCTOU）。这是本卡要修的一个真实竞态。
- 不用乐观锁版本号：单进程 CLI 场景 `BEGIN IMMEDIATE` 已足够；多进程并发由 SQLite 的 `SQLITE_BUSY` + 重试兜底。

### 5.2 审计与注册的同事务性

`audit_event` 与 `registry_entry` 在**同一个 SQLite 库**（`platform.db`），所以同事务可行。若未来审计迁到 PG，则改为「先写本地 outbox、由 flush 异步投递」—— 那时 `emit` 的语义要重新定义，在 §9 备选方案里记为触发条件。

### 5.3 注册面与 owner 表的一致性

**不强一致，用 reconcile 兜底**。理由：tool 的注册路径在 `tool-registry` 里，plugin 的在 `plugin-runtime` 里，把它们改成「必须经 registry-plane」会破坏既有调用方（`rp-tool` 已有 9 个子命令在用）。

所以设计是**单向派生 + 定期校验**：

```
owner 原表  ──(register 时同事务写)──▶  registry_entry
                                          │
                                          ▼
                              rp-registry reconcile（只读，CI 里跑）
                                          │
              MISSING_ENTRY / DANGLING_ENTRY / VERSION_DRIFT
```

CI 加一条 `rp-registry reconcile --db <临时库> --strict`：**新出现的 MISSING_ENTRY 会让 CI 红**。这条就是 F6 门禁①的机器实现。

### 5.4 灰度状态的一致性

`rollout_stage` 在 `registry_entry` 上是**冗余的快照列**，真相在 `registry_entry_rollout` 流水里。写流水时用同事务 UPDATE 快照列。读路径（`list`/`get`）读快照列，避免每次 join 流水表。这是刻意的读写分离，`reconcile` 会校验「快照列 = 流水最新未撤销行」。

---

## 6. 性能与容量

### 6.1 容量估算

| 维度 | 现值 | 三年估算 | 依据 |
|---|---|---|---|
| tool | 51 唯一 id（DB 22 行，其中 20 行脏） | ~200 | 每年 +50 个探测/解析工具 |
| plugin | 0 行（catalog 17 条） | ~40 | knowledge.* 插件族扩张 |
| skill | 125 行 | ~400 | rtis 技能库当前 125，按 F1 口径 |
| workflow | 13 + definition 0 | ~60 | RTIS 方法层 WF-00..WF-12 扩到 WF-30 |
| 其余五类 | 0 | ~150 | parser 按格式、model_provider 按厂商、evaluator 按评测集 |
| **合计** | — | **~850 行** | |

**这个量级下索引设计不需要优化**：`registry_entry` 850 行、`registry_entry_rollout` 按每项每年 4 次变更算是 ~10,000 行、`audit_event` 增量 ~10,000 行。全部远低于 SQLite 的索引退化阈值。

### 6.2 性能预算

| 操作 | 预算 | 测法 |
|---|---|---|
| `rp-registry register`（单条） | < 300 ms（含 AUDIT emit） | 本地 `time`，5 次取中位数 |
| `rp-registry list --kind tool` | < 50 ms | 同上 |
| `rp-registry audit --since 30d` | < 100 ms | 同上 |
| `rp-registry reconcile --strict` | < 2 s（含 51 manifest 解析） | 同上 |

**沿用 F1 的测量纪律**：同参数复跑 ≥5 次取中位数；变化 >50% 才算真实差异（F1 实测噪声 44%–45%）。单个 CLI 调用不测 P95（样本 < 30 无统计意义），这是 F1 对 C2 链路的明确约束，本卡遵守。

### 6.3 不做的性能事

- 不加缓存层（850 行不值得）
- 不做注册面预编译成二进制（同）
- 不 benchmark 与 F1 基线对比（本卡不引入性能回归面，只引入新表）

---

## 7. 兼容与灰度

### 7.1 兼容性矩阵

| 既有调用方 | 是否受影响 | 说明 |
|---|---|---|
| `rp-tool` 9 个子命令 | **零影响** | 不改 tool-registry 的任何签名；只在 `register` 事务末尾追加一次 `emit` |
| `rp-plugin` | 零影响 | plugin-runtime 已有 Emit，本卡只是把词形常量搬进 `registry_actions` 并保留旧常量名做别名 |
| `rp-workflow` | 零影响 | workflow 注册面通过 `authority='external'` 派生，不改 `workflow_definition` 的版本自增语义 |
| `mcp-server` `tools/list` | 零影响 | 仍读 `tool` 表；`registry_entry` 只是新增一层可选的 rollout 过滤位 |
| `RouterManifests::from_dirs` | 零影响 | 本卡**不动**九元组常量（a3 的反面证据就来自这里，见 §8.3） |
| 现有 20 行 tool 脏数据 | 零影响 | `discover()` 带 `WHERE source_system='tool-registry'`，脏行是 `'rtis-registry'`，天然隔离；迁移/下线是 F2 的交付项，不是本卡 |

### 7.2 灰度语义（本卡唯一纯新建项）

**语义定义**（进契约，可被契约测试校验）：

| stage | 语义 | 谁读它 |
|---|---|---|
| `off` | 已登记，不对外暴露 | 发现接口过滤掉 |
| `canary` | 暴露但只按 `rollout_percent` 分流 | 调用方按 entry_id 哈希取模 |
| `on` | 全量 | 默认 |
| `draining` | 不再接新调用，等在飞结束 | 调用方拒新请求 |
| `retired` | 终态，只剩审计 | 一切发现接口过滤 |

**分流契约**（写进 `schemas/registry-entry/v1.json` 的 description，并由契约测试断言）：

```
选中 ⇔ blake3(entry_id || caller_id) mod 100 < rollout_percent
```

- 用 `sha2` 而不用新依赖（`tool-registry` 已有 `sha2 0.10`），取前 4 字节转 u32 再 mod 100。
- **分流决策是纯函数**，`registry-plane::rollout::select(entry_id, caller_id, percent) -> bool`，单测覆盖 0/50/100 边界与单调性。
- **本卡不实现执行器**：真正的流量切分点在 `tool-engine` 的 dispatch 与 `mcp-server` 的 `tools/list` 过滤上。那两处的接入是 F5/F6 的事（MCP Gateway 的运行时在 F5）。本卡只保证「语义有定义、状态有存储、决策函数有单测」。这是刻意的范围切割，写在 §9 备选方案 D 里。

**为什么默认 `off` 而不是 `on`**：迁移 035 上线时 `registry_entry` 是空表，`reconcile` 会一次性派生 51+125+13 行历史注册项。如果默认 `on`，第一次 reconcile 就等于「一次性全量发布所有历史项」—— 那不是灰度。默认 `off` + `rp-registry rollout --entry X --stage on` 逐项放行。

---

## 8. 九类同一模型下的表达（a2）与接入路径（a3）

### 8.1 九类对照表（a2 核心交付）

**公共字段（九类全有，语义一致）**：`entry_id` / `kind` / `entry_key` / `version` / `contract_version` / `authority` / `lifecycle` / `governance` / `trust_level` / `permission_level` / `owner_crate` / `contract_ref` / `content_hash` / `supersedes` / `rollout_stage` / `rollout_percent` / `source_system` / `created_at` / `updated_at` / `schema_version`。

| kind | entry_key 例 | authority | owner_crate | 扩展字段（`registry_entry_ext` 白名单） | 生命周期语义差异 |
|---|---|---|---|---|---|
| `tool` | `rip.doc.parse` | external（`tool`/`tool_version`） | tool-registry | `runtime_type` / `family` / `probe_type` | VALIDATED 后需 health probe 才 ENABLED |
| `plugin` | `knowledge.mitre-attack` | external（`plugin`） | plugin-registry | `plugin_kind` / `source_type` / `lock_sha256` | 12 态压缩成 6 态，映射见 §8.2 |
| `skill` | `active-scan` | external（`skill`） | intel-db | `roles` / `body_ref` / `required_tools` | 无 VALIDATED 概念，DRAFT→REGISTERED 直接映射 |
| `workflow` | `WF-03` | external（`workflow`/`workflow_definition`） | workflow-engine | `trigger_kind` / `compat` / `node_count` | 版本由存储侧自增，不进 contract_version |
| `mcp_gateway` | `rip.mcp.default` | **registry_entry** | mcp-server | `transport` / `prompt_face` / `resource_face` | 单实例，DEPRECATED 表示协议版本退役 |
| `connector` | `http.api.v1` | **registry_entry** | registry-plane | `transport_kind` / `auth_kind` / `egress_policy` | 新增类，无历史包袱 |
| `parser` | `parse.markdown` | **registry_entry** | document-router | `input_formats` / `requires_ocr` / `worker_capability` | 与 Python worker 的 `CAPABILITIES` 列表双向对齐 |
| `model_provider` | `openai.compatible` | **registry_entry** | agent-engine | `api_style` / `models` / `max_output_tokens` | 无 VALIDATED 概念，REGISTERED 即可用 |
| `evaluator` | `evaluate.knowledge` | **registry_entry** | research-engine | `dimensions` / `subject_kinds` / `default_verdict` | 恒 INCOMPLETE 的实现需在扩展字段里声明 |

### 8.2 plugin 12 态 → 公共 6 态映射（唯一有损映射，必须写清）

| plugin.state | registry_entry.lifecycle | 依据 |
|---|---|---|
| DISCOVERED / VALIDATED | REGISTERED | 已登记，未可用 |
| INSTALLED / REGISTERED | VALIDATED | 已落地，待启用 |
| ENABLED / LOADED / ACTIVE | ENABLED | 可用 |
| UPDATE_PENDING | ENABLED + `ext.update_pending=true`（**不用新 state**） | 更新中不改变可用性 |
| DISABLED | DISABLED | 被关 |
| INVALID / ERROR | DISABLED + governance=QUARANTINED | 坏掉并隔离 |
| UNINSTALLED | RETIRED | 终态 |

**反向映射不是双射**：`registry_entry` 的 6 态回到 plugin 12 态需要查 `ext`。这是 acceptable 的，因为**公共模型只承诺「语义一致」，不承诺「无损可逆」**——这条要写进契约 description 的免责句。

### 8.3 a3：新增 Model Provider 的真实样例（内核零改动）

**选 Model Provider 而不是 Tool 作为示例，是因为 tool 的接入路径恰恰需要改内核**：

- 新增一个 `native_rust` 工具要改 `crates/document-router/src/router.rs:72` 的 `const REQUIRED: [&str; 9]`（编译期常量，加第 10 个就得改代码 + 重编译）
- 新增一个 `runtime.type` 要改 `crates/mcp-server/src/dispatch.rs` 的 match 分支（`:272-321` 与 `:571` 的拒绝文案）

**这两处就是「改内核」的具体位置**。所以本卡**不能**用 tool 做 a3 的正例 —— 否则 a3 会被判假绿。选 `model_provider`：它现在只有一个 `ChatProvider` trait（`crates/agent-engine/src/llm_planner.rs:39`）和一个自由字符串 `pins.model_provider`，**没有任何注册路径**，且 trait 已经是实现无关的（`OpenAiCompatibleProvider` 就在兼容 DeepSeek/Moonshot/OpenAI/Ollama）。

**样例**：新增 `model_provider` 注册项 `openai.compatible`（v1.0.0）

交付物：
- `manifests/model-providers/openai.compatible.json`（新文件）
- `schemas/registry-entry/v1.json` 的 `model_provider` 分支（本卡已含）
- 契约测试 `crates/registry-plane/tests/contract_model_provider.rs`

**注册前后 diff（真实、可复现）**：

```diff
$ git status --porcelain
+manifests/model-providers/openai.compatible.json
+crates/registry-plane/tests/contract_model_provider.rs

$ git diff --stat -- crates/agent-engine crates/tool-registry crates/tool-engine crates/mcp-server crates/document-router
(empty)   ← 内核 crate 零改动
```

验证命令与实测结果（写进方案时已跑过一次基线）：

```
$ /media/emo/code/pensting/research-platform/target/debug/rp-tool validate \
    --manifest manifests/tools/rip.doc.parse.yaml
{"command":"validate","content_hash":"3e5dea301358ffdd1bad2727c10a39656b209020fbfbb2b680b5473577c22c87",
 "health":null,"ok":true,"tool_id":"rip.doc.parse","version":"0.1.0"}   EXIT=0

$ /media/emo/code/pensting/research-platform/target/debug/rp-tool register \
    --db .f3probe/base.db --manifest manifests/tools/rip.doc.parse.yaml
{"command":"register","content_hash":"3e5dea30…","health_state":"unknown",
 "lifecycle":"VALIDATED","ok":true,"superseded_previous":false,
 "tool_id":"rip.doc.parse","version":"0.1.0"}                          EXIT=0

$ sqlite3 .f3probe/base.db "select count(*) from audit_event"
1      ← 登记前
1      ← 登记后（未增加）  ★ a4 缺口的实测证据
```

**注意**：因为 `rp-registry` 本期才新建，a3 的完整跑通依赖本卡实现落地。方案阶段的证明是：①注册契约 schema 已定义 ②model_provider 的 `authority='registry_entry'` 已在迁移里 ③样例 manifest 与契约测试的骨架已给出 ④内核零改动的边界用 `git diff --stat` 可机器判定。**真正的红绿由研发在实现阶段给出，测试在 F3 的 test 列复核。**

### 8.4 a4：审计与查询（本节含实测缺口证据）

**三类变更事件**，词形加入 `audit-engine` 的 `pub mod registry_actions`：

```rust
pub const REGISTER: &str = "registry.register";   // 新增
pub const UPGRADE: &str = "registry.upgrade";     // 升级（version 变化）
pub const RETIRE: &str = "registry.retire";       // 下线
pub const ROLLOUT: &str = "registry.rollout";     // 灰度变更（附带，a1 需要）
```

词形选择依据：既有 `plugin_actions` 用 `plugin.<verb>` 的 `dot.` 形式（`plugin.install`/`plugin.enable`/…），本方案按同一形式造 `registry.<verb>`，**不新造词表体系**。

**审计内容**：`AuditEvent{ actor, action, entity_type="registry_entry", entity_id=entry_id, correlation_id, trace_id, detail=JSON{kind, entry_key, version, from_version, to_version, authority} }`。`detail` 存 JSON 是 `domain::audit::AuditEvent` 的既有约定（`detail: Option<String>` 已序列化 JSON）。

**查询命令**（a4 明确要求「查询命令能按时间列出」）：

```
rp-registry audit --db DB [--since 30d|--from ISO8601 --to ISO8601]
                  [--kind tool] [--entry rip.doc.parse] [--action registry.register]
                  [--actor 架构师] [--limit 200] [--format table|json]
```

输出单行 JSON（沿用 `rp-tool` 的 `--format` 风格：默认 table，`--json` 输出单行）。exit 0 成功 / 1 失败 / 2 用法错误（沿用 `rp-tool` 的退出码约定）。

**当前缺口（实测，2026-12-04）**：

```
$ rp-tool audit --help
→ 打印 9 条子命令清单（validate/register/health/reconcile/list/get/run/status/cancel）
→ EXIT=0，无 audit 子命令
```

且 `crates/tool-registry/src/store.rs:1-120` 的 `register` 事务里**没有任何 audit_event 写入**。所以 a4 的「可审计」与「可查」两项都是从零建，不是「已有但没暴露」。

**为什么复用 `audit_event` 表而不新建 `registry_change` 表**：`audit_event`（`migrations/001_init.sql:79-97`）已有 `ts/actor/action/entity_type/entity_id/correlation_id/detail/permission_level/source_system/source_pk` + 索引 `ix_audit_entity(entity_type,entity_id)` / `ix_audit_ts(ts)`，且 `audit-engine` 是**唯一写入出口**（`AGENTS.md` 级别的纪律）。新建表 = 第二套审计体系。所以：**`entity_type='registry_entry'` 复用这张表，靠索引 `ix_audit_entity` 做 `kind`/`entry` 过滤。**

### 8.5 a5：MCP Gateway 与 Connector Hub 的可序列化契约

**关键事实**：全仓 grep `mcp_gateway`/`MCP Gateway`/`connector_hub`/`ConnectorHub` **零命中**；`connector` 的命中全是 TLS 语义（`wsw-poc` 的 `HttpsConnectorBuilder`、`wsw-runtime` 的 `AuditedConnector`/`tls_connector`）。**这两个东西在仓里不存在，a5 是定义新契约，不是改现有实现。** 这一点必须在方案里写明，否则后续会被误判为「已有实现只需暴露接口」。

契约骨架（照 `schemas/research-capability/*.json` 的 request/result 成对风格）：

**`schemas/mcp-gateway/gateway-contract-v1.json`**
```
required: [protocol_version, gateway_id, face, request, correlation]
face ∈ { tools_list, tools_schema, run_tool, run_status, cancel_run, resources_list, prompts_list }
request: 按 face 分支（if/then）
correlation: $defs 六 ID 锚（run_id/trace_id 必填）
响应面（gateway-response-v1）: status ∈ {SUCCEEDED, FAILED, DENIED}，DENIED 专指鉴权不过
```
**可替换性判据**（写进 description）：契约只固定「(face, 入参, 出参, 错误码) 四元组」，不固定传输（stdio/HTTP）、不固定序列化框架、不固定进程模型。现实现 `crates/mcp-server/src/service.rs`（rmcp）是**一个**实现，换掉它不需要改契约文件。

**`schemas/connector-hub/connector-contract-v1.json`**
```
required: [protocol_version, connector_id, transport_kind, auth_kind, operation, request, correlation]
transport_kind ∈ { http_api, mcp_server, local_dir, git, archive }   ← 复用 plugin source_type 五值
auth_kind ∈ { none, bearer, api_key, oauth2, mcp_token }             ← 复用现有鉴权形态
operation ∈ { fetch, verify, list, health }
```
**为什么 `transport_kind` 抄 plugin 的 `source_type` 五值**：`crates/plugin-registry/src/source/mod.rs` 的 `Source` trait 已经把这五类的 `verify`/`fetch`/`default_trust` 语义跑通了。Connector Hub 在语义上就是「Source 的多路复用 + 注册化」。**不复用会造第二套 source 词表**，这正是 PRD 风险表里「假模块化」的反面。

**Connector 的实现边界（本期）**：只出 `pub trait ConnectorHub: Send + Sync` + 一个 `PluginSourceBridge` 假实现（内部转调 `plugin_registry::source`）。真实实现（跨实例、连接池、限流）留给 F5。

---

## 9. 备选方案与取舍

### A. 全量搬迁：把九类业务字段都搬进 `registry_entry`（否决）

- **好处**：一张表查全部，发现接口极简
- **否决理由**：直接违反 `AGENTS.md`「禁止第二套执行/事实体系」。tool 的 `input_schema` 已经是 1485 行校验器的输入，搬走后 `validate.rs` 要重写；plugin 的 `manifest_json` + `lock_sha256` 是升级回滚的依据，搬走会丢掉原子性。且 PRD 风险表明确写「注册表变成新的耦合点」是失败模式。
- **代价接受**：发现接口要 join 两张表（`registry_entry` + owner 表）。850 行量级下无性能问题。

### B. 纯文件注册：`manifests/registry/*.json` 作为唯一事实源，不进 DB（并列稿，见 `proposal-B-files-first.md`）

- **好处**：可 git diff、可 PR 评审、零迁移、天然可回滚
- **否决理由（本稿选 A）**：
  1. a4 要求「变更产生可审计记录 + 按时间列出」。纯文件下「时间」只能靠 git log，而 git log 不含 actor 语义（提交人不等于批准人），且 `rp-registry audit` 无法对**未提交的本地改动**给出记录。
  2. 灰度需要运行时可变状态（`rollout_percent` 随时改），文件改动要走 git commit + 重部署，做不到「改一个数字立即生效」。
  3. 但 B 稿的**清单层**价值保留：`manifests/model-providers/`、`manifests/connectors/` 仍是新增能力的**提交点**，DB 是从清单派生的。这就是 §5.3 的单向派生设计。**所以 A 与 B 不是二选一，A 包含 B 的清单层。**

### C. 用 `CapabilityProvider`（`tool-engine/src/capability.rs`）直接充当注册模型（否决）

- **好处**：已有 `probe`/`get`/`list`/`fingerprint`/`invalidate`/`refresh` 六个方法，词表成熟（`CapabilityStatus` 五态、`ProbeLevel`、`Freshness`、`StaleReason`）
- **否决理由**：该模块的职责注释原文是「宿主**环境事实**读取与 L0 静态探测（只读、不执行目标二进制、不访问网络、不触发安装）」，且「本模块不注册工具、不承载 input/output_schema」。把注册（写）塞进探测（只读）会让 `Missing`（宿主没有）与 `DISABLED`（有人关了）不可区分 —— 与 F1 里 V-07 的 `health_state` 脏值是同一类错误。
- **保留**：复用它的**状态词**用于健康面（不是注册面），见 §3.3。

### D. 本卡直接实现灰度执行器（否决）

- **否决理由**：真正要改的两个落点是 `mcp-server/src/dispatch.rs` 的 `run_tool` 与 `tools/list` 过滤 —— 那是 MCP Gateway 的运行时，属 F5。本卡改它会让 a3「内核零改动」自相矛盾。
- **代价**：本期灰度是「语义有定义 + 状态有存储 + 决策函数有单测」，但**没有真实流量切分**。这个边界必须写进 handoff，否则 F5 会以为已经能用。

### E. 迁移时一次性把 51 个 tool manifest 灌进 `registry_entry`（否决）

- **否决理由**：`rollout_stage` 默认 `off`，一次性灌入 = 一次全量发布。正确做法是 `reconcile` 派生为 `REGISTERED`+`off`，由人逐项 `rollout --stage on`。
- **代价**：上线后 51+125+13 项都是 `off`，需要人工放行。接受 —— 这是「灰度」的定义。

---

## 10. 测试预习（每条验收条件标测试层级）

| 验收条件 | 测试层级 | 覆盖方式 | 可执行断言（供 `studio_task_add_cases` 用） |
|---|---|---|---|
| **a1** 统一注册模型（元数据/命名版本/发现/启停灰度/鉴权 五项写清） | unit | `registry-plane` 的纯函数单测 + 契约 schema 的 `meta` 校验 | `rp-registry contract-test --manifest manifests/model-providers/openai.compatible.json` → exit 0；schema pattern 负控：`entry_key="Bad.Name"` → exit 1 |
| **a2** 九类同一模型表达 + 对照表 | integration | 九类各造一条注册项 → 同一 `registry_entry` 表登记 → `list --kind all` 返回 9 行；ext 白名单负控 | `rp-registry register` ×9 → `rp-registry list --db TMP --format json \| jq '.entries\|length'` == 9；对 `kind=tool` 写 `parser` 扩展字段 → exit 1 且报文含 `not allowed` |
| **a3** 新增 Parser/Model Provider/Tool 不需改内核 | integration | 真实样例 `manifests/model-providers/openai.compatible.json` + `git diff --stat` 断言内核零改动 | `git diff --stat -- crates/agent-engine crates/tool-registry crates/mcp-server crates/document-router` 输出为空（exit 0 + 无 stdout）；`rp-registry register --manifest manifests/model-providers/openai.compatible.json` exit 0 |
| **a4** 变更产生可审计记录 + 按时间列出 | integration | 三动作 register/upgrade/retire 各跑一次，再 `audit --since` 查 | `sqlite3 TMP "select count(*) from audit_event where entity_type='registry_entry'"` == 3；`rp-registry audit --db TMP --kind model_provider --format json` 输出含 3 条且 `ts` 单调不降 |
| **a5** MCP Gateway / Connector Hub 可序列化契约 + 实现可替换 | unit | 契约 schema 的 `$schema` 自检 + 从实现结构体序列化后 `validate` 通过 | `python3 -c "import json,jsonschema; jsonschema.validate(json.load(open('FIXTURE')), json.load(open('schemas/mcp-gateway/gateway-contract-v1.json')))"` exit 0；负控删 `correlation.trace_id` → exit 1 |
| **c-history** 已检索历史结论 | — （不可执行，人工核对） | 本方案 §0 与 §1.1 表格的每条结论都标了实测来源；F1 的 `06-history-retrieval.md` 是上游依据 | 不入用例，用 `studio_task_check` 的 note 写「已检索，F1 06-history-retrieval.md + 本次 grep/实测，命中 V-07/V-11/V-12 三条结论」 |

**e2e 不适用的理由**：F3 交付的是注册契约与 CLI 通道，没有 Web 前端入口（`web/src/routes/` 41 个 tsx 里没有一个与注册面相关，`Layout.tsx` 导航也无此项）。真实 UI 在 F5 之后。写进 `studio_task_test_plan`。

**unit / integration 分界**：`registry-plane` 内部的 rollout 决策、版本比较、ext 白名单校验是纯函数 → unit；涉及 SQLite 事务、九类派生、审计落盘 → integration。

---

## 11. 研发开工包

### 11.1 改动文件清单（按实现顺序）

| # | 文件 | 动作 | 行数量级 | 依赖 |
|---|---|---|---|---|
| 1 | `migrations/035_registry_entry.sql` | 从 `docs/architecture-3.0/audit-f3/proposals/035_registry_entry.sql` 复制 | ~130 | 无 |
| 2 | `schemas/registry-entry/v1.json` | 新建 | ~320 | 1 |
| 3 | `schemas/mcp-gateway/gateway-contract-v1.json` | 新建 | ~180 | — |
| 4 | `schemas/connector-hub/connector-contract-v1.json` | 新建 | ~160 | — |
| 5 | `crates/registry-plane/Cargo.toml` | 新建（deps: database, domain, audit-engine, serde, serde_json, sha2, anyhow） | ~20 | — |
| 6 | `crates/registry-plane/src/lib.rs` | 新建：`RegistryPlane` 门面 | ~180 | 5 |
| 7 | `crates/registry-plane/src/model.rs` | 新建：`RegistryEntry` / `Kind` / `Lifecycle` / `RolloutStage` 枚举 + 词表 | ~260 | 5 |
| 8 | `crates/registry-plane/src/store.rs` | 新建：register/upgrade/retire/rollout 四动作（**含 audit emit，同事务**） | ~340 | 6,7 |
| 9 | `crates/registry-plane/src/rollout.rs` | 新建：`select(entry_id, caller_id, percent) -> bool` 纯函数 | ~60 | — |
| 10 | `crates/registry-plane/src/authz.rs` | 新建：`can_invoke(entry, caller) -> bool` 纯函数 | ~90 | 7 |
| 11 | `crates/registry-plane/src/reconcile.rs` | 新建：owner 表 ↔ registry_entry 双向校验 | ~220 | 8 |
| 12 | `crates/registry-plane/src/connector/mod.rs` | 新建：`pub trait ConnectorHub` + `PluginSourceBridge` | ~140 | 4 |
| 13 | `crates/registry-plane/src/bin/rp-registry.rs` | 新建：8 个子命令 CLI | ~420 | 6-12 |
| 14 | `crates/audit-engine/src/lib.rs` | **改**：加 `pub mod registry_actions`（4 常量 + 文档注释） | +30 | — |
| 15 | `crates/tool-registry/src/store.rs` | **改**：`register` 事务末尾追加 `audit_engine::AuditEngine::emit`（1 处调用，全文约 +12 行） | +12 | 14 |
| 16 | `crates/tool-registry/Cargo.toml` | **改**：加 `audit-engine` 依赖 | +1 | — |
| 17 | `manifests/model-providers/openai.compatible.json` | 新建：a3 真实样例 | ~60 | 2 |
| 18 | `Cargo.toml`（workspace） | **改**：members 加 `crates/registry-plane` | +1 | — |
| 19 | `crates/registry-plane/tests/contract_nine_kinds.rs` | 新建：a2 九类同模型 | ~180 | 13 |
| 20 | `crates/registry-plane/tests/contract_model_provider.rs` | 新建：a3 真实样例 | ~90 | 17 |
| 21 | `crates/registry-plane/tests/audit_query.rs` | 新建：a4 三动作 + 查询 | ~150 | 8,13 |
| 22 | `crates/registry-plane/tests/contract_schemas.rs` | 新建：a5 两契约 validate + 负控 | ~120 | 3,4 |

**内核 crate（agent-engine / tool-engine / mcp-server / document-router / intel-db / research-engine）零改动**，这是 a3 的机器判据。

### 11.2 每步自验命令

```bash
# 步骤 1 后：迁移能跑
cd /media/emo/code/pensting/research-platform/.agents/worktrees/REQ-2026-001-03-076c1b5d
cp ../../../../migrations/platform.db /tmp/f3.db && cargo run -p database --bin rp-admin -- --db /tmp/f3.db migrate
sqlite3 /tmp/f3.db "select count(*) from sqlite_master where name like 'registry_entry%'"   # 期望 3（+1 index 表）

# 步骤 5-13 后：单元测试
cargo test -p registry-plane --offline

# 步骤 14-16 后：既有调用方不回归（关键，必须跑）
cargo test -p tool-registry --offline
cargo test -p audit-engine --offline

# 步骤 17-22 后：集成
cargo test -p registry-plane --offline --test contract_nine_kinds --test contract_model_provider --test audit_query --test contract_schemas

# a3 的内核零改动断言（本卡最重要的一条机器证据）
git diff --stat -- crates/agent-engine crates/tool-engine crates/mcp-server crates/document-router crates/intel-db crates/research-engine
# 期望：无输出

# 全量
cargo test --offline --workspace
```

**注意 `cargo` 必须带 `--offline`**（CI 口径），且 repo 已配 rsproxy 镜像 + vendor。

### 11.3 风险与需确认

| # | 风险 | 影响 | 需谁确认 |
|---|---|---|---|
| R1 | `audit-engine` 成为 `tool-registry` 的新依赖，可能与 `domain` 形成循环 | 编译失败 | 架构师自判：`audit-engine` 只依赖 `database`+`domain`，`tool-registry` 已依赖 `domain`，**无环**。研发实现时用 `cargo tree -p tool-registry` 复验 |
| R2 | `check_version_comparable` 挪进事务后，既有 `rp-tool` 的 TOCTOU 行为改变 | 语义微变（更严） | 架构师裁定：**这是修 bug，不是改契约**；`rp-tool` 的 9 个子命令签名不变 |
| R3 | 九类里 workflow 的 `version` 是 `>=1` 整数而非 semver | 违反公共模型 | **需产品/架构确认**：方案建议 `registry_entry.version` 对 workflow 存 `"1.0.0"` 派生值（映射 `definition.version=1` → `1.0.0`），`ext.workflow_int_version` 存原值。这是有损映射，需批准 |
| R4 | 现有 20 行 tool 脏数据（`source_system='rtis-registry'`）在 reconcile 时会报 20 条 `DANGLING_ENTRY` | CI 红 | **需产品确认**：F2 已把「脏数据迁移/下线」列为交付项。本卡方案是 reconcile 默认**只报 `source_system='tool-registry'` 的行**，脏行单独一个 `--include-legacy` 开关。避免本卡替 F2 背锅 |
| R5 | `Registry :359` 发送时的 `RouterManifests` 白名单可能挡住新的 parser 注册项 | a3 样例被拒 | 架构师自判：a3 样例选 `model_provider` 不选 parser，**绕开该白名单**；parser 的注册路径问题记为 F5 的输入（见 §8.3） |
| R6 | `registry_entry` 默认 `off` 导致上线后 189 项全部不可用 | 运维体感「新东西没用」 | **需运维确认**：这是灰度的定义。放行动作写进发布说明 |
| R7 | 派生派单会话有 `SessionStore` 崩溃前科（F2 卡 `t-ed35592f` agentFailures=3，错误 `session "studio-t-ed35592f-architect" cannot append outside a SessionStore`） | 本卡实现期可能同样挂掉 | **需平台/运维确认**：建议先把 F2 的 SessionStore 问题修掉，再让 F3 进 dev |

### 11.4 交接给下一棒（三句话）

1. **注册面表已定稿**（4 张表，纯追加迁移 035），研发照 `docs/architecture-3.0/audit-f3/proposals/035_registry_entry.sql` 复制进 `migrations/` 即可，**不要改任何既有表的列**。
2. **a3 的正例是 model_provider 不是 tool**，因为 tool 的接入路径要改 `document-router/src/router.rs:72` 的编译期九元组常量 —— 用 tool 做正例会被判假绿；内核零改动用 `git diff --stat` 断言。
3. **灰度只做语义+存储+纯函数决策，不做执行器**；执行点在 F5 的 `mcp-server/dispatch.rs`，这条边界必须传递下去，否则 F5 会以为已经能用。

---

## 12. 附：本方案的实测证据索引

| 结论 | 证据 |
|---|---|
| tool 注册全程不写审计 | `rp-tool register` 前后 `select count(*) from audit_event` 均 1；`rp-tool audit --help` 无该子命令 |
| 九类里五类无承载物 | `grep -rn "mcp_gateway\|MCP Gateway\|ConnectorHub\|connector_hub\|SkillRegistry\|skill_registry"` 零命中（除 intel-db 测试与脚本） |
| 灰度全空白 | `grep -rn "灰度\|canary\|CANARY\|流量切分"` 零命中 |
| plugin 已有审计 | `audit-engine/src/lib.rs` `pub mod plugin_actions` 12 常量；`rp-plugin` 10 处引用 |
| 权限档分布 | 73 manifest 去重后：T0=40 / T1=15 / T2=2 |
| 九元组是编译期常量 | `crates/document-router/src/router.rs:72` `const REQUIRED: [&str; 9]` |
| dispatch 的 runtime.type 是硬编码 match | `crates/mcp-server/src/dispatch.rs:272-321`、`:571` |
| Python worker 已声明 CAPABILITIES | 8 个 worker：2/5/3/1/4/0/2/0 条（`stix_decoder` 与 `tls_inspect` 为 0） |
| 迁移 034 是最新 | `migrations/034_knowledge_source_rights.sql`；`migrations_pg/V0025__*.sql` |
| `audit_event` 表可用 | `migrations/001_init.sql:79-97`，`entity_type`/`entity_id`/`ts` 三列 + 两索引齐备 |
| `audit-engine` 是唯一出口 | `crates/audit-engine/src/lib.rs` 的 `emit`/`emit_best_effort`/`flush`/`trace` |
| 产品达标口径 | `studio_requirement_get` gate.blockers：可执行用例 8/34（24%）< 60% 目标 |
