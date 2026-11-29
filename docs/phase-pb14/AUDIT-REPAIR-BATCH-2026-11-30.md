# 审计修复批（2026-11-30）：错误分类 P0 + M10 vulnerability 权威通道 + 搬家陈旧路径

来源：deep-research 审计报告（/home/emo/Downloads/deep-research-report.md，基线
cf71e603）+ 记忆交接（rip3-progress-pointer / research-platform-env-facts）。
本批按审计优先级清单逐项对账执行，只收口当前代码仍缺的三件。

## 审计项对账（报告 vs 当前 HEAD ff7d7020）

| 审计项 | 状态 | 证据 |
| --- | --- | --- |
| P0 MCP/工具调用错误分类（DB 不可用误报"工具未注册"） | **本批修复** | tool-engine Rejection::Infra（见下） |
| P0 检索写入与索引同步 | 已收口（2026-11-28 PB-010/012） | crates/intel-db/tests/publication_replay.rs（bm25 索引随行更新实证） |
| P0 知识审批流程死锁 | 已收口（2026-11-28） | intel_db::run_migrations pg_advisory_lock（rmcp 并发 tools/call 实录修复） |
| P1 BM25+向量混合检索 RRF | 已在链 | crates/intel-db/src/search.rs（RRF_K=60 + hybrid 入口 + MMR） |
| P1 中文检索召回（2-gram/别名） | 已在链 | crates/search-engine/src/tokenizer.rs（Han 2-gram + CJK_BRIDGE，M8 缺口补充 2026-11-28）+ query.rs 2-gram 短语松弛；检索质量剩余缺口（zabbix 类 POC 全 0、quantum 弃权、qrel 人工标注）按 M8 遗留清单继续，不属本批 |
| P1 宿主机部署（PG 容器→宿主机） | 不采纳 | 审计原文"未经评估不得随意迁移或卸载"；本机既定架构 = podman 直用（rip-pg17 / rip-m4-personal-pg），无迁移动因 |
| P2 技能/工具清单 | 部分收口（本批） | M10 台账 vulnerability 域权威通道接线（见下）；nuclei 通道已在 |
| P2 Nuclei 模板映射 | 已在链 | KSE knowledge.nuclei-templates 14111 条（552 APPROVED / 13559 DISCOVERED），批次审核路由可达 |

## 本批改动

### 1. P0 错误分类：注册表/存储不可用不再误报"工具未注册"

- `crates/tool-engine/src/request.rs`：新增 `Rejection::Infra(String)` 变体，
  category="INFRA"、code=-32603、reason="infrastructure failure (storage/registry
  unavailable): ..."；新增 `classify_registry_error`（NotFound→UnknownTool /
  Storage→Infra / 其余→Structural）+ 单测 `registry_error_classification`。
- `crates/tool-engine/src/lib.rs`：submit 受理两处 Registry 查询（工具存在性 +
  schema 查找）Storage 错误改按 INFRA 上报（原先归 Structural→VALIDATION/-32602，
  即审计指认的"系统错误伪装用户错误"路径）。
- `crates/agent-engine/src/error.rs`：`From<RegistryError>` 同族修复，Storage
  改映射 `AgentError::Storage`，不再混入 Definition（定义引用缺失才是用户错误）。
- `crates/mcp-server/src/dispatch.rs`：rejection_payload 词表注释同步
  （VALIDATION / POLICY_DENIED / INFRA / EXECUTION）。
- 验证：`cargo test -p tool-engine --lib` 57/57（含新分类单测）；mcp-server
  目录面（list_tools/tools/call 的 catalog_error）本就区分 Unavailable/Db→-32603，
  零改动。

### 2. M10 台账 vulnerability 域权威通道接线

- `crates/intel-db/src/batch_review.rs`：apply 新增 vulnerability 分支：
  candidate_id = knowledge_entity_refs.canonical_key（CVE 身份），翻转
  knowledge_entity_source_assessments（V0012）身份源（source_system ∈
  cisa-kev / pocindex；检测模板源留给 nuclei 批次 KSE 通道，不越权）；
  APPROVED 要求 CURRENT 快照（与 knowledge_graph.rs 同门）；DEFERRED 标
  applied 但权威侧不动；未导入实体条目按失败计（诚实面，不做静默吞）。
  undo 新增同域回退：取最近一条评估日志 from_status 回写 + 追加
  "batch review undo" 日志（append-only 触发器约束下的规范回退）。
  dry-run routed 词形：vulnerability → "entity_source_assessments"。
- 台账现状（rip_m4_personal-pg 实测）：895 条全 PENDING（nuclei 200 /
  vulnerability 200 / weapon 100 / poc 41 / poc_sensitive 35 /
  skill_relation_tool 146 / skill_relation_ref 173）；实体图 278 源全
  UNREVIEWED，vulnerability 实体 37（KEV 短名单覆盖），vulnerability 批次
  apply 后未导入条目会按失败列出，属预期。
- weapon / poc / poc_sensitive 保持 ledger_only：candidate_id = rtis:poc:*
  指向 RTIS KB，权威载体 knowledge.rtis-redteam 插件 0 条目（已注册未同步），
  且 sync 干跑被 pin 拦（本地 HEAD ff7d7020 ≠ 钉定 f1be3f4e）。接线前置 =
  `rp-plugin upgrade knowledge.rtis-redteam`（重钉当前 HEAD）→
  `rp-plugin sync`（产 KSE 条目）→ 再把三域路由到
  `rp-plugin review knowledge.rtis-redteam`。重钉属治理动作，单独批执行。
- 测试：`crates/intel-db/tests/batch_review_apply.rs`（RP_TEST_PG_DSN 门控，
  实库 2 测试：apply→undo 全回环 + deferred/未接线域诚实面），本地对
  rip-m4-personal-pg 实跑通过。
- 连带：rip-m4-personal-pg 容器在位（volume rip-m4-personal-pgdata 幸存，
  容器本体此前被外部清理），本批按原 DSN（rip-data/dev/rip-platform-dsn.env，
  600）重建容器，数据完好。

### 3. 搬家陈旧根路径（/home/emo/code/pensting → /media/emo/code/pensting）

修复 5 文件（历史 log/snapshot/.bak/报告类 37 文件不动）：
- integrations/rtis/data/registry/skills-index.json（125 处；gitignored 运行时
  数据，不入库，recommend_skills 载入面已在机修复并实测 125 skills 装载）
- scripts/security-intel/audit_poc_governance.py:75（platform alias）
- migrations/etl_dryrun.py、verify.py、id_audit.py（SRC_CATALOG）
- integrations/rtis/rtis.py:1149 曾一并修复，但 B5 红线
  （first_batch_b5，TOOL-INVENTORY:161 V-3 裁决：RTIS 生产资产零修改）拦截，
  按红线回退，陈旧路径留给 RTIS kit 自身维护流程；
- B2 红线测试（first_batch_b2）按既有机制将 audit_poc_governance.py 登记
  进 audited_security_intel（搬迁修复留痕，先例 = PB-004 evaluate_retrieval.py）。

### 4. fmt 漂移顺带归位

cargo fmt --all 收敛既有漂移 4 文件（tests/src/lib.rs、search-engine 三处
换行重排，纯 rustfmt 规范形，无语义改动）。

## 门禁（收口判据）

- clippy `--workspace --all-targets` 零警告（CI 同口径 `-D warnings` 达标）。
- `cargo test --offline --workspace` 全量绿（含 first_batch_b2 红线复跑绿；
  first_batch_b5 红线按裁决回退 rtis.py 后绿）。
- intel-db 全套件 + PG 门控集成测试（rip_m4_personal-pg）全绿。
- 新增 PG 实测：batch_review_apply 2/2（vulnerability apply→undo 回环 +
  deferred/unwired 诚实面）。

## 审计报告剩余项（不属本批，登记在案）

- 人工 qrel 标注（44 查询/291 行）：待用户（PB-004 双轨强制已拦 AI 轨冒充）。
- PB-002 post-launch（by design）/ PB-007 公网切换执行（产物+探针已备）。
- knowledge.rtis-redteam 重钉+同步 → weapon/poc/poc_sensitive 三域接线。
- 检索质量剩余缺口（zabbix 类 POC 索引覆盖、"quantum" 弃权阈值调参）。
- §十四 b c 面（a 面 DVWA 已收口）。
