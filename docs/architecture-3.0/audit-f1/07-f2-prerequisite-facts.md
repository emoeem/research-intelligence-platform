# F2 前置事实包（为 REQ-2026-001-02 开工准备）

> 来源：REQ-2026-001-01（F1 架构审计）执行期间顺带采集的只读取证
> 采集日期：2026-12-04 ｜ Git HEAD：`2ab9003c335c676cb95f0f4b68ba2e75c99cfa8c`
> 用途：F2「十个 L1 模块契约固化」开工时直接引用，不重复取证

## 一、L1 模块的接口现状：全部裸函数，零 trait

F2 的 a1 要求每个模块给「可序列化接口契约」。现状是**没有任何一个 L1 模块有 trait 抽象**：

| 模块 | 文件 | 行数 | `pub fn` | `pub trait` |
|---|---|---:|---:|---:|
| Knowledge Store（缺） | — | — | — | — |
| Ingestion | `crates/intel-db/src/ingestion.rs` | 1,381 | 4 | **0** |
| Entity & Relation | `crates/intel-db/src/knowledge_graph.rs` | 1,749 | 12 | **0** |
| Retrieval | `crates/intel-db/src/search.rs` | 784 | 9 | **0** |
| Knowledge Card 仓储 | `crates/intel-db/src/card_repo.rs` | 756 | 11 | **0** |

对比：全仓 29 crate 共定义 20 个 `pub trait`，**intel-db 只占 3 个**（`ObjectStore`、`DocumentParser`、`OCRProvider`），且都不在 L1 知识面上。

### 20 个既有 trait（F2 可复用的契约样板）

```
crates/context-broker/src/source.rs:61            ContextSource: Send + Sync      ← 最贴近 L1 契约风格
crates/intel-db/src/object_store.rs:23            ObjectStore: Send + Sync
crates/intel-db/src/parser.rs:167                 DocumentParser: Send + Sync
crates/intel-db/src/parser.rs:173                 OCRProvider: Send + Sync
crates/research-engine/src/capabilities/mod.rs:24 CapabilityExec
crates/verification-engine/src/provider.rs:87     VerificationProvider
crates/verification-engine/src/matcher.rs:59      KnowledgeChannel
crates/tool-engine/src/capability.rs:836          CapabilityProvider: Send + Sync
crates/resource-engine/src/repository.rs:11       ResourceRepository
crates/agent-engine/src/agent_loop.rs:133         Planner
crates/agent-engine/src/broker_link.rs:19         IntentConfirmer
crates/agent-engine/src/tool_link.rs:25           RunDriver: Send + Sync
crates/workflow-engine/src/exec/mod.rs:111        ToolRunDriver: Send + Sync
crates/workflow-engine/src/exec/node_agent.rs:100 AgentNodeDriver: Send + Sync
crates/plugin-registry/src/source/mod.rs:80       Source
crates/runtime-gateway/src/heartbeat.rs:36        HeartbeatProbe: Send + Sync
crates/tool-engine/src/document_fetch.rs:200      Transport
crates/wsw-runtime/src/listener.rs:131            DnsResolver: Send + Sync
crates/wsw-message/src/artifact.rs:88             BodyArtifactRegistrar
crates/agent-engine/src/llm_planner.rs:39         ChatProvider: Send + Sync
```

**建议：`ContextSource`（context-broker）是全仓最干净的 L1 契约样板** —— 它有 `read_one` / `list` 语义、`Send + Sync`、错误类型走 crate 内 `enum`，且已被 4 个源实现（curated_knowledge / plugin / manifest / artifact）实际消费过，不是纸上设计。

## 二、a2 的真实难度：测一个 L1 模块要连带编译 10 个 crate

`cargo tree -p intel-db --depth 999 --edges normal` 的 workspace 内部传递闭包：

```
database, document-router, domain, intel-db, report-engine,
research-engine, runtime-gateway, tool-engine, tool-registry, verification-engine
```

**这是 a2「不引入安全业务代码条件下被调用与测试」的直接障碍** —— 现在 `cargo test -p intel-db` 会把 `tool-engine`（15,785 行）、`verification-engine`（7,562 行）、`report-engine`（3,571 行）全部拉进编译。

**根因是 F1 的 V-01**：`intel-db` 把「仓储」与「编排」塞进同一个 crate，导致 L1 知识面无法独立编译。

**F2 的正确顺序**：先做 V-01 的拆分（`knowledge-store` 纯仓储 + `knowledge-orchestrator` 编排），a2 才有可判定的验收对象。否则 a2 只能给「引入编排后仍可单测」的弱结论。

## 三、a3「数据唯一归属方」的现状：knowledge 表零生产写入方

| 表 | 生产写入路径 | 实测 |
|---|---|---|
| `knowledge`（SQLite 运营核，46 行） | **无** | 全仓 `INSERT INTO knowledge` 仅 3 处，均在 `crates/context-broker/src/sources/curated_knowledge.rs:392/394/396` 的 `#[cfg(test)] mod tests`（第 366 行起）fixture 内 |
| `knowledge_cards`（PG 情报核） | `card_repo.rs:141` `create_card` | ✅ 唯一生产写入方 |
| `knowledge_card_vectors` | `embed_worker.rs:506` | ✅ 唯一生产写入方 |
| `knowledge_entity_refs` | `knowledge_graph.rs:325` `register_entity_ref` | ✅ 唯一生产写入方 |
| `knowledge_entity_source_review_log` | `batch_review.rs:653/933` | ✅ |
| `knowledge_relation_review_log` | `batch_review.rs:567/1050` | ✅ |

**`knowledge` 表的 46 行来自哪**：`etl_run_log` 4 行全部 `etl_script=etl_m6.py` / `etl_version=1.0.0`，target_db 指向 `migrations/platform-dryrun.db`，2026-11-05 一次性灌入（第 1 行 alias 158 / skill 125 / tool 20 / workflow 13；第 2-4 行幂等复跑全 skipped）。`source_system` 全部为 `rtis-knowledge`。

**结论**：SQLite 侧的知识表是**只读展示面 + ETL 历史残留**，PG 侧才是活的知识写入面。a3 的「数据归属矩阵」必须正面裁决这件事：
- 要么承认双核（SQLite 运营核只读、PG 情报核读写），明确「唯一归属」是按核分别成立；
- 要么把 `knowledge` 表降级为投影/缓存，写入只走 PG。

**这是 a3 的唯一真问题，不能绕。**

## 四、a5「契约文档与代码一致的可执行检查」的可行做法

现状：`docs/` 下 68 篇架构文档，**零处有机器校验**。

可行方案（按成本排序）：
1. **签名抽取 + 快照比对**：用 `cargo doc --output-format json`（nightly）或 `syn` 解析 `pub fn` 签名，落 `contracts/*.json` 快照，CI 里比对。零人工。
2. **契约先行**：契约写成 `.rs` 里的 `pub trait` + doc 注释，文档用 `#![doc = include_str!("../contracts/x.md")]` 直接嵌入 —— 文档与代码物理上是同一份。**推荐这条**，因为它同时解决 a1（契约在哪）和 a5（怎么校验）。
3. 最弱的：写一个 `scripts/check_contracts.py` 用正则抓 `pub fn` 名与文档表格比对。**只能验证名字存在，验证不了签名**，不足以支撑 a5。

## 五、给 F2 的四条硬建议

1. **先拆 V-01 再做契约**，否则 a2 无法通过（10 crate 连带编译）。
2. **用 `ContextSource` 作契约样板**，不要从零设计风格。
3. **a3 必须先裁决 SQLite/PG 双核的归属口径**，这是产品决策不是技术决策，需要产品经理拍板。
4. **a5 用 `pub trait` + `include_str!` 做文档即代码**，别写正则检查器。
