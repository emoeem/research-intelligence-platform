# F1-a1 · 模块/服务清单（层归属 · 归属类型 · 负责方）

Date: 2026-12-04
Git HEAD: `2ab9003c335c676cb95f0f4b68ba2e75c99cfa8c`（2026-12-03）
采集方式：`cargo metadata --offline --no-deps`、`find/wc`、`sqlite3`、`grep`。全部数字为本次只读复算，不引用任何历史文档。

> 口径说明：本清单按**实际存在的可执行/可链接单元**列条目，不按目录名。`crates/` 下 28 个目录 + `tests/`（workspace 成员 `rp-eri-parity`）共 **29 个 cargo package**；`docs/architecture-3.0/00-executive-summary.md` 写的「25 crates」是 2026-12-01 的旧值，已被本次实测推翻。

## 1. Rust Core（29 个 workspace 成员）

层归属依据：`L0` = 无依赖地基（domain/database 类）；`L1` = 知识平面（Knowledge Plane）；`L2` = 能力平面（Capability Plane）；`L3` = 智能与编排；`L4` = 领域与应用（含 HTTP 桥、一致性载具）。归属类型 `core` = 通用内核（不含安全业务语义可独立使用），`domain` = 领域包。

| # | crate | src 文件 | src 行数 | L | 归属 | 职责（一句话） | 现存问题 |
|---|---|---|---|---|---|---|---|
| 1 | `wsw-runtime` | 20 | 18,072 | L4 | domain | WebSec 工作台后端：proxy/repeater/fuzzer/websocket/CA | 单 crate 18k 行，含 6 个独立子域（proxy/repeater/fuzz/passive/ws/decoder），是 L1 抽取的最大候选源 |
| 2 | `intel-db` | 29 | 17,015 | L1 | core | 情报库存储与维护、STIX、知识图谱、报告仓储 | **反向依赖 7 个上层引擎**（见 a4 V-01），是"存储层不认识业务"原则的最大破坏点 |
| 3 | `tool-engine` | 21 | 15,785 | L2 | core | Tool 调用受理、ToolRun 状态机、结果信封 | 无违规（dev-dep 环已排除） |
| 4 | `plugin-runtime` | 19 | 11,800 | L2 | core | 插件运行时、ingest、隔离执行 | dev-dep 有 4 个反向边（见 a4 V-05，非违规但需登记） |
| 5 | `agent-engine` | 17 | 10,385 | L3 | core | Agent run、memory、trace、pins | memory 是本地列（`memory_refs_json`），**没有独立 Memory Engine 模块** |
| 6 | `rtis-kit` | 14 | 10,005 | L4 | domain | RTIS 红队知识库 CLI 与 curate/eri/shadow/task | 与 `rtis-search`、`integrations/rtis/rtis_kb.mjs`、`scripts/rtis_kb_worker.py` 构成**四套并行实现**（见 a4 V-06） |
| 7 | `workflow-engine` | 17 | 9,706 | L3 | core | 工作流定义、可恢复执行、checkpoint | 无违规 |
| 8 | `verification-engine` | 13 | 7,562 | L2 | core | 证据校验、matcher、报告校验 | 依赖 `report-engine`（同层内），可接受 |
| 9 | `domain` | 16 | 7,267 | L0 | core | 共享 ID 与领域类型 | 无依赖，地基正确 |
| 10 | `context-broker` | 20 | 7,068 | L2 | core | 有界上下文组装、provenance、打分 | 无违规 |
| 11 | `mcp-server` | 7 | 5,267 | L4 | core | MCP 表面（stdio server） | 深度 7，是最上层，合理 |
| 12 | `wsw-message` | 11 | 4,685 | L4 | domain | WSW 消息/帧编解码 | 属 wsw 域，与 wsw-runtime 同层 |
| 13 | `plugin-registry` | 13 | 4,471 | L2 | core | 插件清单与解析 | 无违规 |
| 14 | `search-engine` | 8 | 4,211 | L2 | core | BM25/向量检索原语 | 无违规 |
| 15 | `document-router` | 6 | 3,574 | L2 | core | 文档解析派发与 IR | dev-dep 依赖 database（a4 V-05 登记） |
| 16 | `report-engine` | 15 | 3,571 | L2 | core | Report IR v1、citation、质量闸 | 无违规 |
| 17 | `tool-registry` | 10 | 3,556 | L2 | core | Manifest 解析、JSON Schema-lite、hash | 无违规；`reconcile_manifests` 只报不注册（a4 V-07） |
| 18 | `rtis-search` | 8 | 3,356 | L0 | domain | RTIS FTS5 检索、分词、排序、治理 | 无依赖，但与 rtis-kit/mjs/py 功能重叠 |
| 19 | `research-engine` | 12 | 2,961 | L2 | core | 七大研究能力**契约**（实现多为 mock） | 7 个能力全是确定性 mock（a4 V-08，有 file:line） |
| 20 | `database` | 7 | 2,924 | L0 | core | SQLite/PG 连接池与迁移 | 无依赖，地基正确 |
| 21 | `plugin-orchestrator` | 3 | 1,721 | L3 | core | 插件编排 | 依赖 intel-db（承接 V-01 传染） |
| 22 | `quality-engine` | 7 | 1,657 | L1 | core | 质量评估规则与评分 | 无违规 |
| 23 | `resource-engine` | 8 | 1,422 | L1 | core | 资源候选与映射 | 无违规 |
| 24 | `unified-search` | 2 | 1,062 | L2 | core | 联邦检索（BM25+vector+RRF+MMR） | **依赖 intel-db**，跨层直连（a4 V-02） |
| 25 | `runtime-gateway` | 3 | 789 | L2 | core | 节点健康、Runner 提交 | 无违规 |
| 26 | `audit-engine` | 1 | 348 | L1 | core | 审计事件落库 | 单文件 348 行，体量与职责不匹配 |
| 27 | `wsw-poc` | 1 | 255 | L4 | domain | WSW POC 片段 | 无依赖，孤立 |
| 28 | `rp-eri-parity` | 1 | 218 | L4 | core | ERI 双通道一致性载具（在 `tests/`） | 一致性载具，非产品代码 |
| 29 | `rp-mcp-parity` | 1 | 9 | L4 | core | REST vs MCP 一致性载具 | 9 行，纯 re-export |

**Rust Core 合计：29 crate / 310 个 src 文件 / 160,722 行。**

> 合计口径：只统计 `crates/*/src/**/*.rs` 与 `tests/*/src/**/*.rs`（即 crate 的 library/binary 源码），不含 `tests/` 目录下的集成测试文件、`benches/`、`examples/`、`build.rs`。按此口径逐行求和得 310 文件 / 160,722 行，与 `crates.json` 的逐 crate 明细一致（28 个 crates/ 目录 + 1 个 tests/ 成员 `rp-eri-parity`；`tests/Cargo.toml` 是单目录布局，其源码在 `tests/src/`）。
>
> 若把集成测试与其它 `.rs` 一并计入，`find crates tests -name '*.rs'` 得 **448 文件 / 221,110 行**；`find crates/*` 得 **443 文件 / 220,277 行**。两个数都对，区别只在口径，引用时必须写明统计范围。

### L1 十模块落点真相（F2 的前置事实，必须先行确认）

PRD 假设 L1 Knowledge Plane 有 10 个模块。实测结果：

| L1 模块 | 独立模块是否存在 | 实际落点 | 判定 |
|---|---|---|---|
| Knowledge Store | ❌ | `grep -r "knowledge_store"` 在 `crates/` **零命中** | **不存在**，需新建 |
| Ingestion | ⚠️ 部分 | `crates/intel-db/src/ingestion.rs` | 有实现，无独立契约 |
| Entity & Relation | ✅ | `crates/intel-db/src/knowledge_graph.rs` | 有 |
| Evidence | ✅ | `crates/agent-engine/src/memory/evidence.rs`、`verification-engine` | 有，但**在 L3 crate 内**（错层） |
| Knowledge Graph | ✅ | `crates/intel-db/src/knowledge_graph.rs` + `tests/unified_knowledge_relations.rs` | 有 |
| Retrieval | ⚠️ 分散 | `search-engine`、`rtis-search`、`unified-search`、`context-broker/src/score.rs` | 四处分散，无统一契约 |
| Context | ✅ | `crates/context-broker/`（整 crate） | 有，但属 L2 |
| Memory | ✅ **有实现，错层** | `crates/agent-engine/src/memory/`（**1,675 行**：`mod.rs` 158 / `task.rs` 320 / `evidence.rs` 600 / `research.rs` 597）；`MemoryStore` 统一入口 + 三类子存储 `TaskMemoryStore`(6 pub fn) / `EvidenceMemoryStore`(6) / `ResearchMemoryStore`(7) + `verify_run_memory_integrity` 完整性对账 | **有实现但埋在 L3 crate 内**（`grep` 确认 `crates/agent-engine/` 之外零引用），属错层，应上移抽取 |
| Version | ❌ | `grep -ri "version_engine\|knowledge_version"` 零命中；知识卡表有 `meta_version`/`schema_version` 但无 revision/rollback 语义 | **不存在**，需新建 |
| Evaluation | ⚠️ 分散 | `quality-engine`、`research-engine::capabilities::evaluator`、`context-broker/src/intent.rs` | 三处分散 |

**结论：10 个模块中 2 个完全不存在（Knowledge Store / Version），3 个分散在多 crate（Retrieval / Evaluation / Ingestion），4 个错层（Evidence / Context / Memory / Entity&Relation 的写入面在 intel-db）。F2 的性质是"先划边界再抽取"，不能按"已有实现只补契约"排期。**

> **本节自查修正（2026-12-04 复核）**：初版把 Memory 判为「伪、只有 `memory_refs_json` 列名」，是错的 —— 只 grep 了 `memory_engine` 这个命名，没搜 `memory/` 目录。实测 `crates/agent-engine/src/memory/` 有 1,675 行真实实现（三类子存储 + 完整性对账），问题不是「没有」而是「埋在 L3 crate 里、外部零引用」。Version 的判定维持「不存在」，但补充依据：知识卡表只有 `meta_version`/`schema_version`（元数据版本与 schema 版本），没有 revision/rollback 语义。
>
> **教训**：grep 模块名只能证明「没有叫这个名字的东西」，不能证明「没有这个能力」。F2 判边界时必须按**能力语义**搜（如 Memory 要搜 `memory/` 目录、`Store` 后缀、`resolve/compress/archive` 方法），不能只搜预期命名。

## 2. Python Workers（8 个 worker 进程 + 2 个共享 worker 实体）

| # | worker 文件 | NAME 常量 | CAPABILITIES 声明数（源码实测） | 被 manifest 引用数 | L | 归属 | 职责 |
|---|---|---|---|---|---|---|
| 1 | `workers/python/catalog_worker.py` | `catalog-extract-worker`（:179） | 2（:181） | 1 | L2 | core | 目录文档抽条目 |
| 2 | `workers/python/embedding_worker.py` | `embedding-worker`（:247） | 5（:249） | 1 | L1 | core | 双后端向量化（hash 256 / bge 512） |
| 3 | `workers/python/evaluation_worker.py` | `evaluation-worker`（:169） | 3（:171） | 1 | L1 | core | 评分执行 |
| 4 | `workers/python/extension_audit_worker.py` | `extension-audit-worker`（:323） | 1（:325） | 1 | L4 | domain | 扩展源码审计 |
| 5 | `workers/python/parsing_worker.py` | `parsing-worker`（:335） | 4（:337） | 1 | L2 | core | 文档解析 |
| 6 | `workers/python/stix_decoder_worker.py` | `stix-decoder-worker`（:60） | 0（:62，空列表） | 1 | L1 | domain | STIX 解码 |
| 7 | `workers/python/stix_interop_worker.py` | `stix-interop-worker`（:116） | 2（:118） | 1 | L1 | domain | STIX 互操作 |
| 8 | `workers/python/tls_inspect_worker.py` | `tls_inspect-worker`（:31） | 0（:33，空列表） | 1（`rip.http.tls_inspect.yaml`） | L4 | domain | TLS 探测（能力由 manifest 的 input/output schema 承担，见下注） |
| 9 | `workers/python/runtime/worker_runtime.py` | `abstract-worker`（:155） | 0（:157，基类默认值，子类覆写） | —（抽象运行时，不直接承载能力） | L2 | core | Worker Protocol v1 抽象运行时 |
| 10 | `scripts/rip_cli_worker.py` | `rip-cli-worker`（:143） | 1 个模板常量（`CAPABILITIES = [CAP]`，:145，实际承载 10 个工具） | 10 | L2 | core | 只读 CLI 薄包装（被 10 个工具复用） |
| — | `scripts/rtis_kb_worker.py` | `rtis-kb-worker`（:64） | 1（:66） | 1 | L4 | domain | RTIS 检索（与 Rust 重复） |
| — | `integrations/rtis/rtis_kb.mjs` | — | — | —（Node 引擎，不经 Worker Protocol） | L4 | domain | RTIS 检索 Node 引擎（**第三套**） |

> **两列取值的复算命令**（换机器/换 HEAD 后须重跑，不要沿用本表的数）：
> - CAPABILITIES 声明数：`python3 -c "import ast,sys;t=ast.parse(open(sys.argv[1]).read());[print(n.lineno,len(getattr(n.value,'elts',[]))) for n in ast.walk(t) if isinstance(n,ast.Assign) and any(getattr(x,'id','')=='CAPABILITIES' for x in n.targets)]" workers/python/<x>_worker.py`
> - 被 manifest 引用数：`grep -h "worker_name" manifests/tools/*.json manifests/tools/*.yaml | sed 's/.*: *"\(.*\)".*/\1/' | sort | uniq -c`（按唯一 tool id 去重后计数）
>
> **`tls_inspect` 的 0 不是孤儿**：`manifests/tools/rip.http.tls_inspect.yaml` 的 `runtime.worker_name` 就是 `tls_inspect-worker`，`command` 直接指向 `workers/python/tls_inspect_worker.py`。它只是没在源码里声明 `CAPABILITIES` 列表（:33 为空），能力契约写在 manifest 的 input/output schema 里。**原稿「孤儿：manifest 指向不存在的能力」的判断是错的，已撤回**（撤回原因：只按 CAPABILITIES 列表推断能力存在性，没有回读 manifest 的 `worker_name`）。

**关键观察：`rip-cli-worker` 一个 worker 承载 10 个不同能力的工具（占 python_worker 类的 53%）。这违反"一个 worker 一个职责"的粒度预期——它是共享 shim，不是能力实体。**

## 3. 前端（React 19 + Vite）

- `web/src/App.tsx:171-222` 路由表：`<Routes>` 块内 **38 个 `<Route>` 标签** = 1 个 `Layout` 包裹层 + 1 个 `index` + 35 个带 `path=` 的真实路径 + 1 个通配 `*`（`:221` `<Navigate to="/" replace />`）→ **可导航页面 36 个**（含 index 首页；明细见 a3）。
  - 口径提醒：只说「38 − 1 个 Layout = 37」会把通配重定向也算成页面。本表统一为 **38 − Layout 1 − 通配 1 = 36**。`grep -c '<Route'` 得 40、`grep -c '<Route '` 得 35、`grep -c 'path='` 得 36 三种口径都不可靠（分别混入 `<Routes>`/`</Route>`、漏掉无空格的写法、漏掉 `index` 与 `*`）。
- `web/src/routes/` 下 41 个 `.tsx`（顶层 28 + `knowledge/` 1 + `research/` 12），合计 **14,825 行**；其中 36 个被 `App.tsx` 作为路由入口引用，另 5 个是 fallback / 共享组件 / 子视图。顶层 28 个文件单算为 10,667 行。
- `web/src/workspaces.ts` 定义 **12 个 WorkspaceId**（dashboard, projects, research, knowledge, tools, plugins, agents, workflows, runs, runtime, settings, websec）。文件头注释明写「Workspace 是界面组织方式，不是领域对象」——**这一句是 F3 的直接依据：前端分组不得成为后端模块边界**。
- `web/src/lib/api.ts` 1,446 行，导出 40+ 个 `fetch*` 函数。

## 4. HTTP 桥与应用层

| 条目 | 位置 | 规模 | L | 归属 |
|---|---|---|---|---|
| HTTP 桥 | `apps/server/rp_server.py` | 9,891 行，82 条 `/api/` 唯一路径 | L4 | core |
| 迁移（SQLite） | `migrations/` | 34 个 `.sql`，最新 `034_knowledge_source_rights.sql` | — | — |
| 迁移（PostgreSQL） | `migrations_pg/` | 25 个，最新 `V0025__research_run_manifest_immutability.sql` | — | — |
| Tool Manifest | `manifests/tools/` | 73 文件 = 50 JSON + 22 YAML + 1 `.bak`；去重后 **51 个唯一 id**（22 个 YAML 中有 21 个与 JSON 同 id，1 个独有：`rip.http.tls_inspect`） | — | — |
| 插件清单 | `manifests/plugins/` | 17 个 | — | — |
| 能力种子 | `manifests/capabilities/host-catalog-seed.json` | 1 个 | — | — |
| 计划包 | `manifests/packs/planned/` | 5 个（browser-automation-p38 / document / mobile-analysis / source-analysis / tpscan-p37） | — | — |
| CI | `.github/workflows/ci.yml` | 263 行，9 个 job | — | — |

## 5. 条目数核对（a1 的"无遗漏"判据）

| 类别 | 实际 | 本清单条目 | 一致 |
|---|---|---|---|
| cargo package | 29 | 29 | ✅ |
| Python worker 文件 | 8（+2 共享 +2 脚本） | 10 + 2 | ✅ |
| 前端可导航页面 | 36（38 `<Route>` − Layout − 通配） | 36 | ✅（a3 有逐条明细） |
| SQLite 迁移 | 34 | 34 | ✅ |
| PG 迁移 | 25 | 25 | ✅ |
| Tool Manifest 唯一 id | 51（实测去重，50 JSON ∪ 22 YAML） | 51 | ✅ |
