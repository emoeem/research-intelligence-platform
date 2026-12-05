# F1-c-history · 已检索的历史结论（命中 / 沿用 / 推翻）

Date: 2026-12-04
Git HEAD: `2ab9003c335c676cb95f0f4b68ba2e75c99cfa8c`

检索方式：`find docs -name "*.md"` 全量枚举 + `grep -rln` 关键词（`crate`/`模块清单`/`依赖图`/`分层`/`L1-L4`）+ 逐篇读头部与结论段。**共命中 68 篇架构/审计类文档，下面按"是否影响 F1 结论"分三类。**

## 1. 直接命中：结论需沿用（5 篇）

### 1.1 `docs/architecture-3.0/` 前 13 篇（2026-12-01，baseline `d402c764`）

这批是 F1 的直接前身。处置：**不重写，在其上补缺口与复核时效性**。

| 文档 | 沿用 | 推翻 |
|---|---|---|
| `00-executive-summary.md` | 分层意图（L1 Knowledge / L2 Capability / L3 Intelligence / L4 Domain） | **「25 crates」→ 实测 29**；**「33 SQLite 迁移」→ 实测 34**；**「31 JSON + 22 YAML」→ 实测 50 JSON + 22 YAML，去重 51 唯一 id** |
| `01-current-architecture.md` | **数据流完全正确**：User task → Agent/Workflow → Context Broker → Tool Engine → Artifact/Evidence → Verification/Synthesis → Citation → Quality → Report。本次实测复核无偏差 | — |
| `02-crate-dependency-map.md` | crate 职责一句话描述准确 | **只列 12 个 crate 的职责，没有依赖边、没有环检测、没有分层** —— 这是 F1-a4 的补齐对象 |
| `07-research-engine-audit.md` | 「七能力全 Partial」—— 本次实测确认，且找到 file:line 级 mock 证据（`citation.rs:1`、`discovery.rs:1`、`extraction.rs:5`、`evaluator.rs:225`） | — |
| `10-reuse-candidate-matrix.md` | 全部 Retain；图数据库「Do not add before load proof」；混合检索「Extend, do not replace」 | — |
| `11-implementation-roadmap.md` | P0–P6 七段；**「No live database copy or write is allowed as an implementation shortcut」** | — |
| `12-acceptance-matrix.md` | License audit 仍 BLOCKED | — |

**沿用结论：`01-current-architecture.md` 的数据流图可以直接作为 F2 的输入，不需要重画。**

### 1.2 `docs/phase0/CURRENT-ARCHITECTURE-INVENTORY.md`（2026-11-09，HEAD `022a717`）

**这是本仓最早的一次模块盘点。但已完全过期：**

| 该文说法 | 现状 | 判断 |
|---|---|---|
| 「6 个 Rust crate + tests 载具」 | 29 个 workspace 成员 | 严重过期 |
| 「3 个 Python worker + 共享 runtime」 | 8 个 worker 文件 + 2 共享 | 过期 |
| 「apps/server/ = M7 只读 Web 工作台」 | 现在是 9,891 行、82 条 API、读写混合 | 过期 |
| 「migrations/ Schema V1-V4」 | 34 个迁移，最新 `034_knowledge_source_rights.sql` | 过期 |
| 「scripts/ 3 个只读维护脚本」 | 现含 `rip_cli_worker.py`（10 工具复用）+ 多个 ETL | 过期 |

**判定：该文的**方法论**可沿用（`路径:行号` + 命令原文 + 实测输出、未验证标「待验证」），**内容全部作废**。F1 的方法论正是照它写的。**

### 1.3 `docs/rip3/00-ARCHITECTURE-AUDIT.md`（2026-11-14，baseline `2744ada`）

**这是全仓审计质量最高的一篇。** 沿用其三条核心结论：

| 结论 | 原文要点 | 本次复核 |
|---|---|---|
| 向量检索未接入 | 「统一 Search Engine 全文 grep `vector\|embedding\|cosine\|similarity` 零命中」「embedding_worker 有真实双后端但生产调用链为零」 | ✅ 仍成立。`crates/search-engine/` 本次未发现向量调用；`embedding_worker.py` 的 manifest 是 `rip.text.embed`，调用方需另行核实 |
| Chunking 缺失 | 「无块级 chunk 表；L2 摘要桶组装（`assemble.rs:273-332`）」 | ✅ 成立 |
| Context Broker 的分层 | 「`policy.rs:43-58` 七分项预算 + `assemble.rs:203-350` 分层装入 + 降级驱逐 `assemble.rs:870-899`」「改动需回归 76/76 selftest」 | ✅ 成立，且这是 **F2 拆分 Context 时必须保住的既有资产** |

## 2. 严重命名冲突（本次审计最重要的发现之一）

### `L0-L3` 与 `L1-L4` 是两个完全不同的东西，同仓库内并存，极易混淆

| 出处 | 记号 | 含义 |
|---|---|---|
| `docs/rip3/00-ARCHITECTURE-AUDIT.md:102`、`docs/rip3/RIP3-ARCHITECTURE-UPGRADE-PLAN.md:441-443` | **L0–L3** | **Context Broker 的 Token 预算分层**：L0 系统规则与任务约束 → L1 知识目录与任务知识地图 → L2 重要知识摘要与核心结论 → L3 真正需要的原文/代码/证据 |
| `docs/architecture-3.0/00-executive-summary.md`、本次 F1 全部产出 | **L1–L4** | **系统架构分层**：L1 Knowledge Plane → L2 Capability Plane → L3 Intelligence → L4 Domain/Application |

**两者数字重叠、含义无关。** 如果 F2/F3 在文档里写「L1 层」而不注明是哪一个，读者必然误解。

**处置建议（写进 F2）：**
- 系统架构层统一写 `AL1`/`AL2`/`AL3`/`AL4`（Architecture Layer），或写全称「L1 Knowledge Plane」。
- Context Broker 预算层保留 `L0–L3` 原记号（因为代码里 `policy.rs` 已这样实现，改名成本大于收益）。
- **本次 F1 的五份文档已全部使用「L1 Knowledge Plane」这类带名称的写法，不单写 `L1`。**

## 3. 同一事实的多处记载（需交叉核对，不作为依据）

| 事实 | 出现在 | 差异 |
|---|---|---|
| 迁移数 | `00-executive-summary.md`(33) / `03-database-schema-audit.md` / 实测(34) | 差 1，因新增 `034_knowledge_source_rights.sql` |
| Tool 数 | `04-tool-registry-audit.md` / `00-executive-summary.md`(31+22) / 实测(50+22 文件 / 51 唯一 id) | **口径不同**：一处按文件数，一处按唯一 id，一处按 DB 行数(22) |
| crate 数 | `00-executive-summary.md`(25) / `02-crate-dependency-map.md`(12 个有描述) / `phase0/...INVENTORY.md`(6) / 实测(29) | **四个不同的数**，分别对应四个时间点的状态 |

**判定：本仓历史上从未有过一次"同一时刻用同一命令数出来"的权威数字。F1 的 a1/a4 是第一次。**

## 4. 未被检索覆盖、但相关的文档（列出以免遗漏）

以下 60+ 篇属于阶段报告/ADR/交接，不含模块清单或依赖图，**不影响 F1 结论**，但 F2/F3 可能需要查：

| 类别 | 文档 |
|---|---|
| ADR（11 篇） | `docs/adr/SK1-INGEST-ADR.md`、`docs/rip3/decisions/ADR-0001..0005`、`docs/phase0/DI-1-ADR-DOC-ROUTER.md`、`DI-2-ADR-CHANNELS.md`、`RT-1-ADR-NATIVE-ADAPTER.md`、`RT-2-ADR-VENV-GOVERNANCE.md`、`RT-3-ADR-POLICY-RESOLVER.md`、`TOOL-RUNTIME-ADR.md`、`docs/ui-redesign/decisions/ADR-001..005`、`docs/rip3/wsw/04-ADR.md`、`WSW-2-ADR.md`、`WSW-3-ADR.md` |
| Runtime 策略 | `docs/phase0/NATIVE-FIRST-HYBRID-RUNTIME-STRATEGY.md`（AGENTS.md 指定的当前权威）、`RT-0-RUNTIME-BASELINE-AUDIT.md`、`RT-0.5-HOST-CAPABILITY-DISCOVERY.md`、`rt05-probes/probe-path-audit.md` |
| 阶段报告 | `docs/rip3/` 下 batches/、`docs/phase6/`、`docs/phase9/MCP_MATURE_LIBRARY_AUDIT_2026-11-14.md`（rmcp 迁移先例）、`docs/phase-pb14/AUDIT-REPAIR-BATCH-2026-11-30.md` |
| 质量审计 | `docs/quality-audit/` 全 11 篇（BASELINE/FINAL-REPORT/ISSUES/M1-M5/TEST-COVERAGE/GIT-BASELINE） |
| WSW | `docs/rip3/wsw/00-RUST-NETWORK-AUDIT.md`、`03-UI-COMPONENT-AUDIT.md` |
| 交接 | `docs/SESSION-HANDOFF.md`（AGENTS.md 指定的唯一状态源）、`HANDOVER-*.md` 6 篇 |
| 计划 | `docs/RIP-2.0-PLATFORM-AND-TOOLING-PLAN.md`、`docs/RIP-SECURITY-KNOWLEDGE-SOURCES-PLAN.md`、`docs/rip3/RIP3-ARCHITECTURE-UPGRADE-PLAN.md` |

## 5. c-history 结论

1. **命中 68 篇，其中 5 篇结论需沿用、1 篇方法论沿用内容作废、1 篇（`rip3/00-ARCHITECTURE-AUDIT`）质量最高应作为范本。**
2. **重大命名冲突已识别：`L0-L3`（Context 预算层）vs `L1-L4`（架构层）。**
3. **历史数字全部不可直接引用**，四个不同的 crate 数（6/12/25/29）分别对应四个时间点。
4. **`docs/SESSION-HANDOFF.md` 是 AGENTS.md 指定的唯一状态源**，F1 未从中取数（避免引入未复核的二手结论），F2 起应以此为准。
