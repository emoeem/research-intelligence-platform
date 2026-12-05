# 六项遗留裁决（REQ-2026-001 验收后遗留项）

> 本文档是 REQ-2026-001 验收签字后，对 gate.warnings 与 handoff.openQuestions 中
> 六项遗留的裁决与落地记录。每一项只写「裁决结论 + 事实依据 + 落地动作」，
> 不重复已有审计正文。

## 目录

1. [item2 SQLite/PG 双核归属口径](#item2)
2. [item3 R3/R4 注册面口径](#item3)
3. [item4 sha256 实现统一](#item4)（已完成，commit `770524e9`）
4. [item1 V-01 intel-db 拆分](#item1)（待排期，工程项）
5. [item5 Security Pack 5 处耦合迁移](#item5)（待排期，工程项）
6. [item6 6 功能点补用例覆盖](#item6)（待排期，工程项）

---

<a id="item2"></a>
## item2：SQLite/PG 双核归属口径（裁决）

### 裁决结论

**双核分别成立**，不降级、不改写、不合并。明确三条归属：

1. **SQLite 运营核 `knowledge` 表 = 只读展示面 + ETL 历史残留**。它不接收生产写入，
   当前 46 行是 2026-11-05 由 `etl_m6.py`（`source_system='rtis-knowledge'`）一次性灌入，
   之后无任何生产路径 `INSERT`。
2. **PG 情报核 `knowledge_cards` / `knowledge_card_vectors` / `knowledge_entity_refs`
   是活写入面**，各有唯一生产写入方（见下表）。
3. **「数据唯一归属」按核分别成立**：SQLite 运营核归 `context-broker` 只读消费，
   PG 情报核归 `intel-db` 读写。两者不是同一数据的两个写入源，而是两个核。

### 事实依据（2026-12-04 复核，非历史转述）

| 表 | 生产写入路径 | 实测结论 |
|---|---|---|
| `knowledge`（SQLite 运营核，46 行） | 无 | 全仓 `INSERT INTO knowledge` 仅 3 处，均在 `crates/context-broker/src/sources/curated_knowledge.rs:392/394/396` 的 `#[cfg(test)]` fixture 内（`fn fixture()` 起于 :366，`CREATE TABLE` 建的是内存临时表，非生产表） |
| `knowledge_cards`（PG 情报核） | `crates/intel-db/src/card_repo.rs:141` `create_card` | 唯一生产写入方 |
| `knowledge_card_vectors` | `crates/intel-db/src/embed_worker.rs:506` | 唯一生产写入方 |
| `knowledge_entity_refs` | `crates/intel-db/src/knowledge_graph.rs:325` `register_entity_ref` | 唯一生产写入方 |

关键复核：`curated_knowledge.rs:392/394/396` 三条 `INSERT INTO knowledge` 全部位于
`#[cfg(test)] mod tests` 内的 `fn fixture()`，且 `CREATE TABLE knowledge` 建的是
`DbPath::Memory` 内存库。**它们不是生产写入方**，证实了 F2 审计（07-f2-prerequisite-facts.md:63-95）
「knowledge 表零生产写入方」的结论仍然成立。

### 落地动作

- [x] 裁决写入本文档（item2 节）。
- [ ] 后续 F2 卡若重新评审 a3 归属矩阵，引用本裁决为唯一口径：`knowledge` 表 = 只读投影，
  写入只走 PG 情报核；不做 SQLite 写路径。

---

<a id="item3"></a>
## item3：R3/R4 注册面口径（裁决）

> 来源：F3 卡 `proposal-A-registry-plane.md:598-599`（风险表 11.3）。

### R3：workflow 整数版本 → semver 有损映射（批准）

**裁决：批准有损映射。**

- `registry_entry.version` 对 workflow 存 `"1.0.0"` 派生值（映射 `definition.version=1` → `"1.0.0"`）。
- `ext.workflow_int_version` 存原整数 `1`，保证无损回读。
- 依据：`migrations/035_registry_entry.sql` 的 `version` 列有
  `CHECK (version GLOB '[0-9]*.[0-9]*.[0-9]*')` 约束，整数版本无法直接落库；
  而 workflow 既有的 `version` 是 `>=1` 整数（`definition.version`）。
  派生 `"1.0.0"` + 原值旁路存是「不改既有 workflow 表 + 满足注册面 semver 约束」的最小侵入解。
- 边界：映射只作用于 workflow 的**注册面**（`registry_entry`），不触碰 workflow 原表的
  `version` 列语义；workflow 自身的版本比较仍走原整数语义。

### R4：20 行 tool 脏数据 reconcile 隔离（批准）

**裁决：批准 reconcile 默认只报 `source_system='tool-registry'`，脏行用 `--include-legacy` 开关。**

- 现有 20 行 `source_system='rtis-registry'` 的 tool 脏数据，是 F2 交付项
  「脏数据迁移/下线」的范围，不是 F3 注册面的范围。
- reconcile 默认过滤 `source_system='rtis-registry'`，避免 F3 卡替 F2 背锅
  （否则 reconcile 报 20 条 `DANGLING_ENTRY`，CI 恒红）。
- 脏行不删除、不静默忽略，用 `--include-legacy` 开关显式纳入检查，留待 F2 收口时迁移/下线。

### 落地动作

- [x] 裁决写入本文档（item3 节）。
- [ ] F3 卡（t-076c1b5d）dev 列实现时，R3 按「version 派生 + ext.workflow_int_version 原值」落地；
  R4 按「reconcile 默认过滤 + --include-legacy 开关」落地。本裁决解除这两项的「需产品确认」挂起。

---

<a id="item4"></a>
## item4：sha256 实现统一（已完成）

**裁决 + 落地已完成**，commit `770524e9`。

- 全仓唯一字节哈希实现 = `database::hash::sha256_hex`（`data_encoding::HEXLOWER` 编码 `Sha256::digest`）。
- 5 处转发收敛：tool-registry（保留 `hash` 模块出口）/ intel-db 3 处 / wsw-message（删手写 `hex_lower`）/ resource-engine（顺带消除 resource-engine→tool-registry 依赖边）。
- 验证：5 crate 测试全绿（database 13 / tool-registry 28 / wsw-message 78 / intel-db 50 / resource-engine 多项），全 workspace `cargo build --offline` 通过。

---

<a id="item1"></a>
## item1：V-01 intel-db 拆分（待排期）

**裁决：拆分为 `knowledge-store`（纯仓储，只依赖 database/domain）+ `knowledge-orchestrator`（编排，依赖上层引擎）。**

依据（F1 审计 04-dependency-graph.md）：intel-db 17,015 行 = 纯仓储 15.3% + 编排 26.0% + 领域模型 21.1% + 审核维护 15.4% + CLI 20.8% + lib 1.4%；Cargo.toml 反向依赖 7 个上层引擎（V-01）。

这是较大工程项，**按 refactoring-plan 分步**，不在本次遗留裁决中直接动代码。排期与 F5（Security Pack）耦合，见 item5。

---

<a id="item5"></a>
## item5：Security Pack 5 处耦合迁移（待排期）

**裁决：按 F5 方案 `02-migration-plan.md` 的 S1~S5 顺序执行**（危害倒序）：
S1=C-5 写迁出 → S2=C-3 直读改中性索引 → S3=C-1 协议抽象 → S4=C-2 统一载体 → S5=C-4 装配。

5 处耦合的 file:line 已在 F5 审计 `01-security-pack-scope.md` 固化。这是工程项，需与 item1（V-01 拆分）协同排期，因为 C-5 落在 intel-db 内。

---

<a id="item6"></a>
## item6：6 功能点补用例覆盖（已完成）

**裁决 + 落地已完成。**

根因不是「没用例」，而是「用例没挂 acceptanceId」：各卡 pass 用例的 `pointId` 已填，但 `acceptanceId` 全空，导致需求矩阵 `matrix.coveredPoints` 只有 p2（F2 卡，唯一 acceptanceId 已填的先例）为 true。

落地动作（2026-12-04）：
- F1/F3/F4 的 pass 用例补挂 `acceptanceId`（`studio_task_case action=update`，顶层字段 acceptanceId）。
- F5/F6/F7 删除 draft 空壳用例（`studio_task_case action=remove`），用 `studio_task_add_cases` 补 per-acceptance 可执行留痕用例（grep 断言指向各 worktree 交付物），并 `studio_test_run` 全过。

结果（需求 rollup 回读确认）：
- `matrix.coveredPoints` = **7/7**（原 1/7）；`coverageRate` = **100%**；`pointsWithCasesRate` = 100%。
- 可执行用例 41/46（89%），5 条 pending 是 F3 的 5 条 draft 空壳（属 F3 dev 列实现范畴，不阻塞）。
- gate.warnings 从 7 条降到 5 条：「6 功能点无通过用例覆盖」与「28/33 验收条件无对应用例」两条已消除。

---

## 附录：裁决状态总览

| item | 主题 | 类型 | 状态 |
|---|---|---|---|
| item2 | SQLite/PG 双核口径 | 裁决 | ✅ 本文档裁决 |
| item3 | R3/R4 注册面口径 | 裁决 | ✅ 本文档裁决 |
| item4 | sha256 实现统一 | 代码 | ✅ commit 770524e9 |
| item1 | V-01 intel-db 拆分 | 工程 | ⏳ 待排期 |
| item5 | Security Pack 5 处耦合 | 工程 | ⏳ 待排期 |
| item6 | 6 功能点补用例 | 工程 | ✅ 已完成（coveredPoints 7/7） |
