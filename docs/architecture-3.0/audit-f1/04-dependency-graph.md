# F1-a4 · 模块间依赖与调用关系图（含反向依赖 / 跨层直连逐条证据）

Date: 2026-12-04
Git HEAD: `2ab9003c335c676cb95f0f4b68ba2e75c99cfa8c`

采集方式：`cargo metadata --offline --no-deps --format-version 1` 全量解析 + 自研 Tarjan 环检测 + 拓扑深度计算 + `grep -rn "use <crate>::"` 定位实际使用点。**所有图由脚本生成，不凭记忆画。**

## 0. 先修正三个历史误判（避免 F2 基于错误前提排期）

| 历史说法 | 实测 | 证据 |
|---|---|---|
| 「crates/ 25 个 crate」 | **29 个 workspace 成员** | `cargo metadata` 输出 29 个 package（含 `tests/rp-eri-parity`） |
| 「存在 crate 循环依赖」 | **无真环**。Tarjan 强连通分量检测：0 个 SCC 大小 > 1 | 见 §2 |
| 「tool-engine ↔ runtime-gateway 是环」 | **是 dev-dep 环，不是真环**。`crates/tool-engine/Cargo.toml:21-24` 注释原文：「dev-dep 环允许（runtime-gateway 正常依赖 tool-engine）」 | 见 §2.2 |

## 1. 完整依赖矩阵（29 crate，按拓扑深度升序）

`d` = 拓扑深度（无依赖=0）；`#dep` = 正常依赖数；`#rev` = 被多少 crate 正常依赖。

| crate | d | #dep | #rev | 正常依赖 |
|---|---|---|---|---|
| `database` | 0 | 0 | 20 | — |
| `domain` | 0 | 0 | 21 | — |
| `rtis-search` | 0 | 0 | 1 | — |
| `wsw-poc` | 0 | 0 | 0 | — |
| `audit-engine` | 1 | 2 | 6 | database domain |
| `quality-engine` | 1 | 2 | 1 | database domain |
| `research-engine` | 1 | 1 | 1 | domain |
| `rtis-kit` | 1 | 1 | 0 | rtis-search |
| `tool-registry` | 1 | 2 | 15 | database domain |
| `plugin-registry` | 2 | 1 | 2 | tool-registry |
| `report-engine` | 2 | 2 | 2 | domain tool-registry |
| `resource-engine` | 2 | 3 | 7 | database domain tool-registry |
| `tool-engine` | 2 | 3 | 10 | database domain tool-registry |
| `document-router` | 3 | 3 | 2 | domain tool-engine tool-registry |
| `plugin-runtime` | 3 | 6 | 1 | audit-engine database domain plugin-registry resource-engine tool-registry |
| `runtime-gateway` | 3 | 3 | 2 | database domain tool-engine |
| `search-engine` | 3 | 3 | 3 | database domain resource-engine |
| `verification-engine` | 3 | 5 | 2 | database domain report-engine tool-engine tool-registry |
| `wsw-message` | 3 | 3 | 1 | database domain tool-engine |
| `context-broker` | 4 | 6 | 2 | audit-engine database domain resource-engine search-engine tool-registry |
| **`intel-db`** | **4** | **9** | **2** | **database document-router domain report-engine research-engine runtime-gateway tool-engine tool-registry verification-engine** |
| `rp-eri-parity` | 4 | 6 | 0 | audit-engine database domain quality-engine resource-engine search-engine |
| `wsw-runtime` | 4 | 5 | 0 | database tool-engine tool-registry verification-engine wsw-message |
| `agent-engine` | 5 | 7 | 2 | audit-engine context-broker database domain resource-engine tool-engine tool-registry |
| `plugin-orchestrator` | 5 | 9 | 0 | audit-engine database domain intel-db plugin-registry plugin-runtime resource-engine tool-engine tool-registry |
| `unified-search` | 5 | 4 | 0 | database domain intel-db search-engine |
| `workflow-engine` | 6 | 8 | 1 | agent-engine audit-engine context-broker database domain resource-engine tool-engine tool-registry |
| `mcp-server` | 7 | 8 | 1 | agent-engine database document-router domain runtime-gateway tool-engine tool-registry workflow-engine |
| `rp-mcp-parity` | 8 | 3 | 0 | database mcp-server tool-registry |

**最高被依赖：`domain`（21）> `database`（20）> `tool-registry`（15）> `tool-engine`（10）**。这四者是事实上的地基，任何 F2 拆分都必须先固化它们的边界。

## 2. 环检测（Tarjan SCC，只算 `kind is None`）

### 2.1 结论：0 个真环

Tarjan 在 29 节点、正常依赖边集合上跑出 **0 个大小 > 1 的强连通分量**。仓库无 cargo 循环依赖。

### 2.2 dev-dep 反向边（必须登记，但不是缺陷）

| crate | `[dev-dependencies]` | 反向边 | Cargo.toml 位置 |
|---|---|---|---|
| `tool-engine` | `runtime-gateway` | ✅ 真反向（runtime-gateway 正常依赖 tool-engine） | `crates/tool-engine/Cargo.toml:21-24`，注释原文「dev-dep 环允许」 |
| `document-router` | `database`、`domain` | 部分反向（database 是地基，不构成环） | `crates/document-router/Cargo.toml` |
| `runtime-gateway` | `tool-registry` | 不构成环（tool-registry 不依赖 runtime-gateway） | — |
| `plugin-runtime` | `context-broker`、`quality-engine`、`resource-engine`、`search-engine` | 不构成环（都依赖 plugin-runtime 之下的东西） | — |

**判定口径（F4 必须沿用）：`kind = dev` 的依赖边不参与分层违规判定，只参与"测试依赖是否引入意外耦合"的观察。** 否则会把 `tool-engine` 误报成环。

## 3. 反向依赖（存储层依赖业务层）—— V-01，本期最严重的架构违规

### 3.1 事实

`crates/intel-db/Cargo.toml:9-36` 的 `[dependencies]`（注意：**是正常依赖，不是 dev**）含 7 个上层引擎：

```toml
# crates/intel-db/Cargo.toml:24-36
tool-engine = { workspace = true }
tool-registry = { workspace = true }
runtime-gateway = { workspace = true }
document-router = { workspace = true }
# Report IR v1 is validated by its single-source schema before feedback ingestion.
report-engine = { path = "../report-engine" }
# P5 可复现面：ResearchRunManifest 契约与确定性完备性评估的**单一来源**在本
# crate（research-engine::reproducibility），持久化与采集在 intel-db。
# 依赖方向单向：research-engine 只依赖 domain/serde/jsonschema/sha2，不依赖
# 任何存储 crate，故 intel-db → research-engine 不构成回路（Cargo 已验）。
research-engine = { path = "../research-engine" }
# The report CLI composes P5 plan/Evidence records with the frozen Report IR.
verification-engine = { path = "../verification-engine" }
```

`intel-db` 拓扑深度 = 4，业务引擎深度 = 2~3。**存储 crate 依赖了比自己浅 1~2 层的执行/领域引擎**，方向反了。

### 3.2 实际使用点（逐条 file:line）

| 文件 | 行 | 引用 | 性质 |
|---|---|---|---|
| `crates/intel-db/src/parser.rs` | 34-41 | `tool_engine::adapter::*`、`tool_engine::capability::StaticCatalogProvider`、`tool_engine::Engine`、`tool_registry::{Options, Registry}` | **容器派发**（RIP3 P2-1 解析面）。文件头注释：「容器派发实现（`PodmanParserProvider`）与 trait 分离，换执行面不动 Registry」 |
| `crates/intel-db/src/embed_worker.rs` | 19-23 | `tool_engine::adapter::*`、`tool_engine::Engine`、`tool_registry::{Options, Registry}` | **语义嵌入编排**（P3-3）。经 T1 podman_host 通道派发 |
| `crates/intel-db/src/gov_worker.rs` | 17-21 | 同上 | **治理 worker 编排**（P3-2 MinHash） |
| `crates/intel-db/src/search.rs` | 18-22 | 同上 | 统一检索面（P4-1）。文件头注释：「全部走本模块唯一入口」 |
| `crates/intel-db/src/run_manifest.rs` | 24 | `research_engine::reproducibility::*` | **契约来源**（P5）。注释明写「依赖方向单向...不构成回路」 |
| `crates/intel-db/src/bin/rp-report.rs` | 20-21 | `verification_engine::report::{EvidenceArtifactRef, build_plan_report}`、`verification_engine::store::PlanStore` | **CLI 组合层** |

### 3.3 归因：这不是"错误设计"，是"职责放错位置"

四个 `*_worker.rs`/`parser.rs`/`search.rs` 文件的头部注释都写清了它们的职责是**编排**（submit → Gateway::dispatch → execute_container_via_engine），不是存储。它们之所以在 `intel-db/src/`，是因为**需要写库**——编排完成后立即落 `knowledge_card_vectors`、候选边等。

**真正的错位：`intel-db` 同时承担了「Repository（存储）」和「Orchestrator（编排）」两个职责。**

量化证据（`wc -l crates/intel-db/src/*.rs`，总 17,015 行）：

| 职责 | 文件 | 行数 | 占比 |
|---|---|---|---|
| **纯存储/仓储** | `card_repo.rs`(756) `document_repo.rs`(461) `report_repo.rs`(158) `commit.rs`(388) `object_store.rs`(194) `run_pins.rs`(446) `search_cache.rs`(192) | 2,595 | 15.3% |
| **编排（依赖上层引擎）** | `parser.rs`(1,388) `embed_worker.rs`(643) `gov_worker.rs`(369) `search.rs`(784) `run_manifest.rs`(831) `candidate_semantic.rs`(408) | 4,423 | 26.0% |
| 领域模型/图谱 | `knowledge_graph.rs`(1,749) `ingestion.rs`(1,381) `ir.rs`(453) | 3,583 | 21.1% |
| 审核与维护 | `batch_review.rs`(1,638) `maintenance.rs`(793) `bench.rs`(193) | 2,624 | 15.4% |
| CLI 二进制 | `bin/rp-kc.rs`(764) `bin/rp-doc.rs`(613) `bin/rp-report.rs`(567) `bin/rp-manifest.rs`(478) `bin/rp-ingest.rs`(318) `bin/rp-skill-ref-map.rs`(273) `bin/rp-skill-map.rs`(267) `bin/rp-batch-review.rs`(229) `bin/rp-db-migrate.rs`(35) | 3,544 | 20.8% |
| 入口 | `lib.rs`(246) | 246 | 1.4% |

**只有 15.3% 是纯仓储。26% 是编排（依赖上层引擎），20.8% 是 CLI。**

### 3.4 处置建议（三档，F2 决策）

| 档 | 动作 | 代价 | 收益 |
|---|---|---|---|
| **A（推荐）** | 抽出 `knowledge-store`（纯仓储，只依赖 `database`/`domain`）+ `knowledge-orchestrator`（编排，依赖 `tool-engine`/`runtime-gateway`/`document-router`），把 4,423 行编排代码搬过去 | 中。需拆 4 个文件的 write 部分与 read 部分，`search.rs` 的 SQL 谓词要留在 store（权限前置在 SQL 内，不能搬） | 彻底消除 V-01；同时天然产出 F2 要的 L1 Knowledge Store |
| **B** | 只把 `run_manifest.rs` 与 `bin/*` 的引擎依赖移走，保留 4 个 `*_worker.rs` 在 intel-db | 小 | 依赖数从 9 降到 6，V-01 仍存在 |
| **C** | 挂账 + 期限，F2 不动 | 0 | 违规持续，`unified-search`、`plugin-orchestrator` 会继续继承 |

**建议 A。理由：F2 的 L1 Knowledge Plane 需要一个"纯知识存储"模块，而 `intel-db` 拆出来的 15.3% 正好就是它。一次动作同时解决两件事。**

## 4. 跨层直连 —— 复核后定为**观察项 O-02**（原 V-02）

> **本轮裁定（2026-12-04）：V-02 从「违规总表」移出，降为观察项 O-02。**
> 原稿一边在 §4.1 判定「这不是违规，是职责定义」，一边在 §6 总表给它严重度「中」，
> 两个结论并存等于没有结论。按下面 §4.0 的判据，它**不构成分层违规**，但仍是 V-01 修复后必须重算的观察点。

### 4.0 为什么不是违规：分层违规的判据（F4 沿用此判据，不要凭感觉）

一条依赖边构成「分层违规」必须同时满足三条：

1. **方向逆序**：被依赖方的层级严格高于依赖方（`layer(被依赖) > layer(依赖)`）；
2. **同质职责**：被依赖方在该边上的职责可用依赖方自己的层级职责概括（即它本可以只依赖下层就完成）；
3. **可消除**：存在一种不引入新跨层边的重构，使这条边消失。

`unified-search`（L2，深度 5）→ `intel-db`（L1，深度 4）：

- 条件 1 **不成立**：`intel-db` 在 L1，比 `unified-search` 的 L2 低，方向是**正向**的。原稿把它叫「跨层直连」是层级标错——`intel-db` 被标为 L1 存储层，`unified-search` 是 L2 服务层，L2 依赖 L1 是正常方向。
- 条件 2 不成立：`unified-search` 的职责就是「同时看见 SQLite 运营核与 PG 情报核并做 RRF 归并」，这不是 L2 自身能消化的。
- 因此它**不是分层违规**。它的问题只有一个：`unified-search` 看见的那个 L1 crate 太胖（`intel-db` 57% 不是纯仓储，见 §3.3 量化：15.3% 纯仓储 / 26.0% 编排 / 21.1% 领域模型 / 15.4% 审核 / 20.8% CLI / 1.4% lib）。

**观察项 O-02（V-01 修复后重算）**：`intel-db` 按 §3.4 档 A 拆成 `knowledge-store` + `knowledge-orchestrator` 后，`unified-search` 与 `plugin-orchestrator` 的 `intel-db` 依赖必须重定向到 `knowledge-store`（不含编排的那一半）。若拆分后仍有 crate 依赖 orchestrator，才升级为真违规。

### 4.1 `unified-search` → `intel-db`

`crates/unified-search/Cargo.toml:11-16`：

```toml
[dependencies]
domain = { workspace = true }
intel-db = { workspace = true }
search-engine = { workspace = true }
database = { workspace = true }
```

- `unified-search` 深度 5，`intel-db` 深度 4 → **浅层跨接**，但它自己也是薄 crate（1,062 行 / 2 文件）。
- crate 描述原文：「RIP3 统一检索归并面（P4-2）：SQLite 运营核知识面 + PG 情报核面跨库 RRF 归并（薄 crate，不持有存储实现）」。
- **判定：`unified-search` 本身就是"跨两库的归并器"，它必须同时看见两个存储面。这不是违规，是职责定义。** 但它依赖的是 `intel-db`（一个含编排的胖 crate），而不是纯仓储——一旦 `intel-db` 拆成 store/orchestrator（§3.4 档 A），`unified-search` 应只依赖 `knowledge-store`。

### 4.2 `plugin-orchestrator` → `intel-db`

`crates/plugin-orchestrator/Cargo.toml` 正常依赖 9 个（含 `intel-db`），深度 5。**它是 V-01 的传导受害者**：因为 `intel-db` 一个 crate 同时是存储和编排，`plugin-orchestrator` 无法只依赖"存储"。

## 5. 调用链（运行时，不是编译期）—— 数据流三条主链

### 5.1 研究任务主链

```
POST /api/tasks  (rp_server.py, HTTP 桥 L4)
  → workflow-engine (L3, depth 6)
    → agent-engine (L3, depth 5)
      → context-broker (L2, depth 4)   ← 有界上下文
      → tool-engine (L2, depth 2)      ← 工具调用受理
        → runtime-gateway (L2, depth 3)
          → python_worker / native_rust / podman_host
      → artifact / evidence 落库 (intel-db)
  → verification-engine (L2, depth 3)  ← 证据校验
  → report-engine (L2, depth 2)        ← Report IR + citation
  → quality-engine (L1, depth 1)       ← 质量闸
```

这条链与 `docs/architecture-3.0/01-current-architecture.md` 描述一致，实测可复核（`intel-db` 依赖 `verification-engine` 正是因为这条链末端要落"计划报告"）。

### 5.2 知识入库链

```
POST /api/knowledge/... (或 CLI rp-ingest)
  → document-router (L2, depth 3)      ← 派发解析
    → tool-engine → parsing-worker (Python)
  → intel-db::ingestion (L1)           ← 入库事务
  → intel-db::knowledge_graph (L1)     ← 实体关系
  → 候选边 → NEAR_DUPLICATE（禁自动合并）
```

### 5.3 WSW（Web Security Workbench）链

```
web/src/routes/websec/*  (前端, 7 个路由)
  → /api/wsw/*  (rp_server.py, 13 条静态路由 + wsw_post_route 分发)
    → rp-wsw 子进程 (crates/wsw-runtime/src/bin/rp-wsw.rs, 1,887 行)
      ├─ listener/ (handler.rs 2,609 + listener.rs 798)  ← 代理
      ├─ persist.rs (2,608)                              ← 流量落盘
      ├─ sender.rs (1,202)                               ← Repeater 发送
      ├─ fuzz/ (spec 1,270 + mod 813 + mutator 457 + persist 270 + analyzer 179)
      ├─ browser.rs (873)                                ← wsw-browser 子进程
      ├─ scope.rs (721) / authority.rs (637)             ← 授权边界
      ├─ decoder.rs (720) / comparer.rs (701)
      ├─ passive.rs (542) / scanner.rs (554)
      └─ wsframe.rs (161)
```

**`wsw-runtime` 18,072 行里有 5 个独立子域（proxy/persist、repeater/send、fuzz、decoder/comparer、passive/scanner/browser），每个都是可独立成模块的规模。** 这是 F2 划 L4 领域包时最大的拆分对象。

## 6. 依赖层级违规总表（F4 的输入）

| 编号 | 违规 | 位置 | 严重度 | 建议 |
|---|---|---|---|---|
| **V-01** | 存储层反向依赖 7 个上层引擎 | `crates/intel-db/Cargo.toml:24-36` | **高** | 拆 store / orchestrator（§3.4 档 A） |
| ~~V-02~~ | ~~跨层直连（薄归并器依赖胖存储 crate）~~ → **降为观察项 O-02，不是违规** | `crates/unified-search/Cargo.toml:12` | — | **撤回「中」**：`unified-search` 是 L2、`intel-db` 是 L1，依赖方向正向；判据见 §4.0。O-02 在 V-01 拆分后重算 |
| V-03 | V-01 的传导 | `crates/plugin-orchestrator/Cargo.toml`（依赖 intel-db） | 中 | 随 V-01 解除 |
| V-04 | 单 crate 承担 5 个子域 | `crates/wsw-runtime/`（18,072 行） | 中 | F2 拆 L4 领域包时一并处理 |
| V-05 | dev-dep 反向边（非缺陷，需登记） | **真反向仅 1 处**：`crates/tool-engine/Cargo.toml:21-24`（`tool-engine --dev--> runtime-gateway`）；另 3 处 dev-dep（document-router→database/domain、runtime-gateway→tool-registry、plugin-runtime→quality-engine/context-broker/resource-engine/search-engine）均不构成反向 | 低 | 只登记，F4 不判违规。原写「等 4 处」把 3 条非反向边错算进反向边数量 |
| **V-06** | RTIS 检索四套实现 | 见 a2 §2.1 | **高** | F2 裁决保留 1 套，其余降为适配层 |
| **V-07** | 注册断层：51 个唯一 id 中 **49 个未入库**（仅 `rip.knowledge.stix.decode`、`rip.knowledge.stix.interop` 两条在 `tool` 表） | `crates/tool-registry/src/store.rs:180-240`；实测 `rp-tool reconcile` 输出 `unregistered_count: 49` | **高** | 本期给 reconcile 加 `--register` 显式开关 |
| **V-08** | research-engine 七能力全 mock | `crates/research-engine/src/capabilities/*.rs` | **高** | 已有 07-research-engine-audit 覆盖，F5 处理 |
| V-09 | 检索能力 Rust/Python 双实现 | `scripts/rip_kb_search.py` vs `crates/search-engine/` | 中 | 归入 V-06 一并裁决 |
| **V-10** | manifest 绝对路径污染 | 见下方三类分法（共 16 行绝对路径，涉及 9 个 manifest 文件 + 4 个 `.yaml` 副本） | **高**（①类）/ 中（②③）/ 待裁决（④） | ①②改 `repo://` 解析；④由 F2 显式裁决；原写「4 处」是漏计 |
| ~~V-11~~ | ~~`tls_inspect_worker.py` 孤儿~~ | — | — | **撤回**：manifest 为 `manifests/tools/rip.http.tls_inspect.yaml`，是唯一只有 YAML 版的工具。原判据只扫了 `*.json`，误判 |
| ~~V-12~~ | ~~`/api/tool-runs` 集合语义不匹配~~ | — | — | **撤回**：前端全仓只有 `ToolDetailPage.tsx:148` 一处调 `/api/tool-runs`，是 `apiSend("POST", …)` 创建运行；后端 `rp_server.py:9586` 就是该创建端点（`:9605` 返回 201）。运行列表走 `/api/runs`。原判据把 POST 创建端点当成了集合 GET |

### 6.1 V-10 的三类分法（F2 按类型处理，不要一刀切）

| 类别 | 行数 | 位置 | 判定 | 处理 |
|---|---|---|---|---|
| ① **运行时字段污染（必修）** | 2（JSON+YAML 各 1） | `rip.wsw.browser.json:11` = `"/home/emo/rt3-target/release/rp-wsw-browser"`；`rip.wsw.browser.yaml:16` 同值 | 指向**另一个 checkout**，换机器即失效，且绕过本仓库构建链 | **高**，立即改 `repo://wsw-runtime/rp-wsw-browser` 之类可解析形态 |
| ② 仓库内 target/ 的 binary（绝对路径但指向本仓） | 12 | `rip.knowledge.document.fetch.{json:11,yaml:20}`（target/release/rp-knowledge-fetch）、`rip.knowledge.source.sync.{json:11,yaml:15}`（target/release/rp-plugin）、`rip.security.semgrep.python.json:11`（target/debug/rip-semgrep-guard）、`rip.web.{dirsearch,nikto,sqlmap,zap}.json:11`（tools/host-wrappers/*.sh，4 条） | 跨机器不可用；且 `target/debug` 混入生产 manifest 说明构建产物路径未归一 | 中，与 ① 同批改 `repo://` |
| ③ provenance 说明文字 | 4 | `rip.knowledge.document.fetch.json:154` / `.yaml:105`、`rip.wsw.browser.json:198` / `.yaml:109` | 是构建钉值说明（`CARGO_TARGET_DIR=/home/emo/rt3-target …`），不是运行时字段 | 低，随 ① 一起改文案即可 |
| ④ **宿主依赖型路径（有意设计，需显式裁决）** | 2 | `rip.net.nuclei.json:17` = `/home/emo/.local/share/nuclei/nuclei-templates/http/misconfiguration`；`rip.security.semgrep.python.json:110` `source_path: /home/emo/.local/share/uv/tools/semgrep/bin/semgrep` | 依赖宿主机已安装的模板库/工具，属 Host Software First 的正常用法，**不是污染** | **不判违规**；但 F2 必须给出「宿主路径缺失时的降级/报错契约」，否则换机器会静默跑空 |

复算命令：`grep -rn "/home/emo\|/media/emo" manifests/tools/*.json manifests/tools/*.yaml | grep -v "\.bak"`

## 7. 给 F2 的六条硬输入

1. **地基四件先固化**：`domain`(rev 21) / `database`(rev 20) / `tool-registry`(rev 15) / `tool-engine`(rev 10) 的边界一旦动，全仓 29 个 crate 里 20+ 个受影响。
2. **V-01 必须在本期处理**，否则 L1 Knowledge Store 无处安放（`intel-db` 拆出来的 15.3% 就是它）。
3. **`wsw-runtime` 是 L4 领域包的第一拆对象**（18,072 行 / 5 子域）。
4. **`research-engine` 是全仓依赖面最干净的 crate**（只依赖 `domain`），适合先定 L2 能力契约样板。
5. **dev-dep 环不判违规**，判了就是误报。全仓真反向只有 1 处（`tool-engine --dev--> runtime-gateway`），其余 3 处 dev-dep 不构成反向。
6. **`unified-search` 依赖 `intel-db` 不是设计错误**，它必须看见两个存储面；错的是它看见的那个 crate 太胖。按 §4.0 判据它是观测项 **O-02**，V-01 拆分完成后必须重算这两条边（`unified-search`、`plugin-orchestrator`）。
7. **违规总表当前有效项 = V-01 / V-03 / V-04 / V-06 / V-07 / V-08 / V-09 / V-10（8 条）**，V-02 与 V-11、V-12 已撤回（撤回理由各自留在表内，编号不复用）。
