# F1-a5 · 基线指标采集方案（关键链路 / 采集口径 / 阈值）

Date: 2026-12-04
Git HEAD: `2ab9003c335c676cb95f0f4b68ba2e75c99cfa8c`

本文每个数字都来自本次只读复算或本机真跑，**不引用任何历史文档里的基线数字**。凡与旧文档冲突，以本文为准并显式标注冲突。

## 0. 结论先行：当前只有一条链有耗时数据，其余是零数据

| 层级 | 链路 | 持久化耗时字段 | 实测行数 | 能否建基线 |
|---|---|---|---|---|
| L2 工具执行 | `tool_run` | ✅ `duration_ms`（`migrations/005_tool_contract.sql:34-65`） | **7** | ⚠️ 只能做"当前值快照"，不能做分布/分位 |
| L3 智能编排 | `agent_run` | ✅ `created_at/started_at/finished_at` | **0** | ❌ 零数据 |
| L3 工作流 | `workflow_run` | ✅ 同三列 | **0** | ❌ 零数据 |
| L2 上下文组装 | `context_manifest` | ✅ 有表 | **0** | ❌ 零数据 |
| L2 报告 | `artifact` | ✅ `created_at` | **0** | ❌ 零数据 |
| L1 知识检索 | `knowledge` | ⚠️ 只有 `hit_count`，**无耗时列** | 46 | ❌ 无耗时字段 |
| L4 HTTP 表面 | `/api/metrics` | ❌ **进程内字典，重启清零** | — | ❌ 不可作基线（§2.1） |
| L1 存储引擎 | SQLite 微基准 | ✅ JSON 落盘 | 本次已跑 | ✅ 可作回归基线 |

**这意味着 F1 现在无法给出"关键链路耗时/错误率"的分布基线，只能给出：(a) 唯一有数据的链路的原始快照；(b) 一个可复跑的存储层微基准；(c) 补齐采集能力的分阶段方案。硬要把 7 条记录说成"基线指标"是造假。**

## 1. 关键链路清单（先定义"关键"，再谈采集）

判定标准：**用户可感知 + 跨越 ≥ 2 个 crate + 有持久化落点**。按这个标准从 32 条 HTTP 路由里筛出 6 条：

| # | 链路 | 起点 | 途经 | 终点（落表） | 当前数据 |
|---|---|---|---|---|---|
| **C1** | 研究任务全链 | `POST /api/tasks` | workflow-engine → agent-engine → context-broker → tool-engine → runtime-gateway → 执行面 | `research_task` / `agent_run` / `tool_run` / `artifact` / `evidence` | research_task 42、agent_run 0、artifact 0 |
| **C2** | 单次工具执行 | `POST /api/tool/submit`（或 Agent 内部调用） | tool-engine → runtime-gateway → python_worker/native_rust/podman_host | `tool_run` | **7 行**（唯一有耗时的） |
| **C3** | 知识检索 | `GET /api/knowledge`、`/api/search`、`/api/curated-pocs/search` | unified-search → search-engine + rtis-search + intel-db::search | 无落点（纯读） | 无耗时字段 |
| **C4** | 文档入库 | `POST /api/documents/import` | document-router → tool-engine → parsing-worker → intel-db::ingestion → knowledge_graph | `knowledge_ingest`、`knowledge` | knowledge_ingest 0、knowledge 46 |
| **C5** | WSW 代理会话 | `POST /api/wsw/`（listener 启停）→ 流量经代理 | wsw-runtime listener → persist | `wsw_exchange`、`wsw_session` | **均 0** |
| **C6** | WSW Repeater 发送 | `POST /api/wsw/repeater/send` | rp-wsw send 子进程（`rp_server.py:7364`） | `wsw_repeater_send`、`wsw_repeater_tab_version` | 0 |

**C1/C3/C4/C5/C6 目前全部无可用耗时数据。只有 C2 有 7 条。**

## 2. 采集口径（数据来源 / 采样 / 阈值）

### 2.1 立刻排除的数据源：`/api/metrics`

`apps/server/rp_server.py:286-312`：

```python
API_METRICS_LOCK = threading.Lock()
API_METRICS = {
    "requests": 0,
    "errors": 0,
    "latency_ms_total": 0,
    "status": {},
}

def record_api_metric(status: int, duration_ms: int) -> None:
    with API_METRICS_LOCK:
        API_METRICS["requests"] += 1
        API_METRICS["latency_ms_total"] += max(duration_ms, 0)
        ...

def handle_api_metrics(_conn, _params) -> dict:
    ...
    return {
        "requests": requests,
        "errors": errors,
        "average_latency_ms": round(latency_total / requests, 3) if requests else 0.0,
        "status": status,
    }
```

**三个致命限制：**
1. **进程内 dict，无持久化**。`rp_server` 重启即清零，无法做跨版本对比。
2. **只有 average，没有分位数**。`latency_ms_total / requests` —— 一条 30s 的慢请求会被平均掉，P95/P99 不可得。
3. **无维度**。不分路由、不分 tool、不分 caller。

**判定：`/api/metrics` 只能做"进程健康检查"，不能进基线。任何拿它当基线来源的方案都是错的。**

### 2.2 唯一可用来源：`tool_run`（C2）

表定义 `migrations/005_tool_contract.sql:34-65`，可用字段：

| 字段 | 类型 | 基线用途 |
|---|---|---|
| `tool_id` | TEXT | 维度：按工具分组 |
| `status` | TEXT CHECK 8 态（QUEUED/WAITING_FOR_RUNNER/PREPARING/RUNNING/SUCCEEDED/FAILED/TIMED_OUT/CANCELLED） | 错误率分子分母 |
| `error_category` | TEXT CHECK 9 类（VALIDATION/INPUT/TIMEOUT/CANCELLED/EXECUTION/POLICY_DENIED/DEPENDENCY/INFRA/RUNNER_UNAVAILABLE） | 错误归因 |
| **`duration_ms`** | INTEGER | **耗时唯一来源** |
| `created_at` / `started_at` / `finished_at` | TEXT | 队列等待时长 = `started_at − created_at` |
| `usage_json` | TEXT | 资源用量（需进一步核对各 adapter 是否真填） |
| `environment_json` | TEXT | 环境标识（区分 native/worker/container） |
| `budget_json` | TEXT | 超时预算，用于判定"是否接近超时" |

**采集 SQL（基线脚本的核心，可直接执行）**：

```sql
-- 按工具的唯一耗时快照（当前表只有 7 行，等价于明细）
SELECT
  tool_id,
  status,
  error_category,
  duration_ms,
  created_at,
  started_at,
  finished_at,
  CAST((julianday(started_at) - julianday(created_at)) * 86400000 AS INTEGER) AS queue_wait_ms
FROM tool_run
ORDER BY created_at;

-- 按工具的聚合（样本足够后启用）
SELECT
  tool_id,
  COUNT(*)                                              AS n,
  SUM(status = 'SUCCEEDED')                             AS ok,
  ROUND(1.0 * SUM(status <> 'SUCCEEDED') / COUNT(*), 4) AS error_rate,
  ROUND(AVG(duration_ms), 1)                            AS avg_ms,
  MIN(duration_ms)                                      AS min_ms,
  MAX(duration_ms)                                      AS max_ms
FROM tool_run
GROUP BY tool_id
HAVING COUNT(*) >= 30          -- 样本 < 30 不出分位数，只出明细
ORDER BY n DESC;
```

### 2.3 分位数口径（样本足够后）

SQLite 无内置 `percentile`。两个可选口径，F2 需二选一并固定：

| 口径 | 写法 | 适用 |
|---|---|---|
| **A：窗口函数** | `SELECT duration_ms, ROW_NUMBER() OVER (ORDER BY duration_ms) rn, COUNT(*) OVER () n FROM tool_run WHERE tool_id = ?`，然后在应用层取 `rn/n` 对应分位 | SQLite ≥ 3.25（本仓已满足，`schema_version` 表 34 行说明迁移跑过） |
| **B：近似分位** | `ORDER BY duration_ms LIMIT 1 OFFSET (n*95/100)` | 简单，但大表要扫 |

**建议 A。理由：本仓已有 `ROW_NUMBER()` 使用先例，且能一次算出 P50/P95/P99。**

### 2.4 采样方式

| 链路 | 采样策略 | 理由 |
|---|---|---|
| C2 工具执行 | **全量**（每行都记，不做采样） | 量小（7 行/3 天），全量成本可忽略 |
| C1 研究任务 | **全量** | 42 个任务，全量可承受 |
| C3 知识检索 | **需要先加字段**：在 `knowledge.hit_count` 基础上加 `last_retrieval_ms`，或新建 `retrieval_metric` 表 | 当前**根本没有耗时落点**，不是采样问题，是缺失问题 |
| C5/C6 WSW | **全量** | 表已存在（`wsw_exchange`、`wsw_repeater_send`），只缺耗时列，需补 |

**关键判断：C3/C5/C6 的瓶颈不是"采样率不够"，是"没有采集点"。F2 必须先在 schema 上加列/加表，采集方案才有意义。**

### 2.5 阈值（当前只能给"告警线"，给不出"基线偏离线"）

因为零数据，**无法计算"正常范围"**。**产品裁决二（2026-12-04）叠加一条硬约束：C2 当前只有 7 条样本（< 30），禁止出 P95/P99 等任何分位数字**；C1/C3/C5/C6 只许写 `blocked`，不许写耗时数字。下表已按此重排：

| 链路 | 指标 | 阈值 | 依据 | 状态 |
|---|---|---|---|---|
| C2 | `rip.knowledge.stix.decode` **单次实测值**（不是 P95） | 3 次观测均落在 7,398 / 7,524 / 7,774 ms（均值 7,565），**只登记实测明细**；给出「单次 > 10,000 ms 即人工复核」的**观察线**，不作为基线 | n=3 < 30，按 §6 第 3 条不出分位数 | **明细观察**（非基线、非 provisional 阈值） |
| C2 | `rip.knowledge.stix.interop` **单次实测值** | 183 / 200 / 246 ms（均值 210），同上只登记明细；观察线「单次 > 1,500 ms 即复核」 | n=3 < 30 | **明细观察** |
| C2 | 任意工具 error_rate | **不出百分比阈值**（7 条样本里 1 条 = 14.3%，无统计意义）；只登记明细：1/7 为 `INPUT` 类，属调用方输入问题 | n=7 < 30，百分比无意义 | **明细登记**，待 P5 出报告后再定线 |
| C2 | `error_category=INFRA/RUNNER_UNAVAILABLE` 占比 | > 0 即告警 | 语义二值：基础设施故障本不该出现，与样本量无关 | **可以硬定** |
| C1 | 任务端到端 | 待定 | `agent_run` = 0，**无采集点** | blocked（禁止写任何耗时数字） |
| C3 | 检索 | 待定 | `knowledge` 链路无耗时列 | blocked（禁止写任何耗时数字） |
| C5/C6 | 代理 / 发送 | 待定 | `wsw_exchange` / `wsw_repeater_send` 无耗时列 + 表空 | blocked（禁止写任何耗时数字） |

**"可以硬定"的那一条（INFRA/RUNNER_UNAVAILABLE > 0 即告警）是当前唯一不需要基线的阈值，因为它的语义是二值的：系统基础设施故障不该出现。**

**P4 是本篇的前置硬门槛**：`rip3_phase8_sqlite_compare.py` 未把 `parameters` 写进报告之前，任何「这次比上次快/慢」的结论都不可复现，一律不予采纳（见 §5 的 P4 条目与 §6 第 4 条）。

## 3. 存储层微基准（唯一能立即建立的回归基线）

### 3.1 脚本与口径

脚本：`scripts/rip3_phase8_sqlite_compare.py`（CI 的 `performance-smoke` job 用的就是它，`.github/workflows/ci.yml:226-232`）。

固定参数（与 CI 一致）：`--docs 1000 --chunks-per-doc 10 --workers 4 --queries 20`。
产出：JSON，含 `index_build_seconds`、`retrieval{p50,p95,max,mean}`、`concurrency{throughput,p50,p95}`、`concurrent_writes{rows_per_second}`、`storage`、`memory`、`backup_restore`。

### 3.2 本期实测（本次真跑，非引用）

```
命令：python3 scripts/rip3_phase8_sqlite_compare.py \
        --docs 1000 --chunks-per-doc 10 --workers 4 --queries 20 \
        --output-dir docs/architecture-3.0/audit-f1/baseline
时间：2026-12-04T06:58:39Z
输出：docs/architecture-3.0/audit-f1/baseline/phase8-sqlite-20261204T065839Z.json
```

| 指标 | 本期值 | 2026-11-23 历史值 | 变化 |
|---|---|---|---|
| `index_build_seconds` | **0.008** | 1.719 | ⚠️ 见 §3.3 |
| `index_rebuild_seconds` | **0.009** | 3.747 | ⚠️ 见 §3.3 |
| `retrieval.p50_ms` | 0.118 | 0.169 | −30% |
| `retrieval.p95_ms` | 0.132 | 0.253 | −48% |
| `retrieval.max_ms` | 0.134 | 0.258 | −48% |
| `retrieval.samples` | 20 | 100 | **不可比**（查询数不同） |
| `concurrency.throughput_qps` | 4,872.63 | 2,750.89 | +77% |
| `concurrency.p95_ms` | 0.938 | 10.401 | −91% |
| `concurrent_writes.rows_per_second` | 111,111.11 | 148,148.15 | −25% |
| `storage.database_bytes` | 2,428,928 | 2,416,640 | +0.5% |
| `backup_restore.verified` | true | true | — |
| `memory.process_max_rss_bytes` | 25,698,304 | — | — |

历史文件：`docs/rip3/benchmarks/phase8-sqlite-20261123T082842Z.json`（`retrieval.samples=100`）。

### 3.3 两组数字不可直接比——必须先修口径，否则每次都会得出"性能提升了 200 倍"的假结论

**参数记录在 `environment` 字段里（不是 `parameters`）**，实测两份报告都有：

| 字段 | 历史（2026-11-23） | 本期（2026-12-04） |
|---|---|---|
| `environment.docs_target` | 100,000 | 1,000 |
| `environment.chunks_per_doc` | 10 | 10 |
| `environment.workers` | 16 | 4 |
| `environment.queries` | 100 | 20 |
| `environment.python` | 3.14.10 | 3.14.10 |
| `environment.sqlite_version` | 3.54.1 | 3.54.1 |
| `tiers` 数量 | 3（1k / 10k / 100k） | 1（1k） |

**规模差了 100 倍。逐项归一化后的结论：**

| 指标 | 历史 | 本期 | 归一化后是否可比 | 判断 |
|---|---|---|---|---|
| `index_build_seconds` | 1.719（100 万 chunk） | 0.008（1 万 chunk） | ✅ **归一化后可比** | 1.719 µs/chunk vs **0.800 µs/chunk**，本期快 2.1 倍。脚本逻辑是 `INSERT INTO chunks_fts(chunks_fts) VALUES('rebuild')`（`scripts/rip3_phase8_sqlite_compare.py:63`），耗时随 chunk 数线性增长，**不是 bug，是规模差异** |
| `retrieval.p50/p95` | 0.169 / 0.253 ms（100 样本） | 0.118 / 0.132 ms（20 样本） | ⚠️ 部分可比 | 查询只命中 1 条 `markerx{docs//2}`，**数据量不影响单次查询耗时**，但样本量差 5 倍，分位数不稳定 |
| `concurrency.throughput_qps` | 2,750.89（16 worker） | 4,872.63（4 worker） | ❌ **不可比** | worker 数不同，吞吐不可横向比 |
| `concurrent_writes.rows_per_second` | 148,148（8 worker / 4000 行） | 111,111（同参数） | ✅ 同参数可比 | 本期慢 25%，但绝对值都在 10 万级，属测量噪声范围（0.036s vs 0.027s，单次计时） |

**修正后的结论（此前一版草稿曾误判为"215 倍异常"，已自查纠正）：**
1. `index_build_seconds` 的 215 倍差距**完全是规模差异**（100 万 vs 1 万 chunk），归一化后是合理的 2.1 倍差异。
2. **真正的不可比项是 `concurrency.throughput_qps`**（worker 数 16 vs 4）。
3. `retrieval` 分位数受样本量影响（100 vs 20），只能作趋势参考。

**处置（写进 F2）：**
1. 报告已有 `environment` 记录参数，**问题不是"缺参数"，而是"参数不在顶层、容易被忽略"**。建议在报告顶层加 `parameters` 镜像（3 行代码），避免误比。
2. 基线对比**必须同 `workers` 同 `queries` 同 `docs_target`**，否则只比归一化指标（µs/chunk、ms/query）。
3. `concurrent_writes` 是唯一三参数都相同的可直比项，应作为回归主指标。

**这条是本次审计里最容易误用的数据，必须显式拦截。**

### 3.4 测量噪声实测（同参数跑两次，间隔 61 秒，同一台机器）

| 指标 | 第 1 次 | 第 2 次 | 偏差 |
|---|---|---|---|
| `concurrent_writes.rows_per_second` | 111,111.11 | 160,000.00 | **+44.0%** |
| `retrieval.p95_ms` | 0.132 | 0.192 | **+45.5%** |
| `retrieval.p50_ms` | 0.118 | 0.125 | +5.9% |
| `index_build_seconds` | 0.008 | 0.008 | 0% |

报告：`baseline/phase8-sqlite-20261204T065839Z.json`、`baseline/phase8-sqlite-20261204T065940Z.json`。

**结论：单次运行的偏差可达 45%。任何"改动后跑一次，数字变好了"的结论都不可信。** 建立基线必须：

| 要求 | 下限 |
|---|---|
| 同一配置重复次数 | **≥ 5 次**，取中位数与 P95 |
| 对比判定 | 变化幅度 > **50%** 才认为是真实变化（小于此值落在噪声带内） |
| 报告落盘 | 每次一个 JSON，全部保留，不覆盖 |

**这条直接推翻"跑一次就对比"的做法。** 当前 `docs/rip3/benchmarks/` 只有一个历史文件，本身就说明历史上从未做过重复测量。

## 4. 数据量快照（2026-12-04 实测，作后续对比锚点）

`migrations/platform.db`（服务端 `DEFAULT_DB`，`apps/server/rp_server.py:131`）全部非空表：

| 表 | 行数 | 表 | 行数 |
|---|---|---|---|
| `entity_alias` | 1,273 | `workflow_registry_meta` | 1 |
| `knowledge_source_entry` | 706 | `research_plan_event` | 1 |
| `evidence` | 700 | `knowledge_source_rights_review_log` | 1 |
| `review` | 165 | `knowledge_source_rights` | 1 |
| `skill` | 125 | `audit_event` | 1 |
| `resource_source` | 81 | `workflow_run` | **0** |
| `resource` | 81 | `agent_run` | **0** |
| `knowledge` | 46 | `artifact` | **0** |
| `research_task` | 42 | `context_manifest` | **0** |
| `schema_version` | 34 | `wsw_exchange` | **0** |
| `tool_version` | 22 | `wsw_session` | **0** |
| `tool` | 22 | `wsw_repeater_send` | **0** |
| `workflow` | 13 | `wsw_fuzz_job` | **0** |
| `tool_run` | 7 | `knowledge_ingest` | **0** |
| `etl_run_log` | 4 | `research_evidence` | **0** |

### 4.1 与旧文档的冲突（必须记录，避免后续误引）

| 旧文档说法 | 实测 | 判定 |
|---|---|---|
| 「25 crates」 | 29 | 旧 |
| 「33 SQLite 迁移」 | 34（最新 `034_knowledge_source_rights.sql`） | 旧 |
| 「31 JSON + 22 YAML」 | 50 JSON + 22 YAML + 1 `.bak` = 73 文件，去重后 **51 唯一 id**（`native_rust` 29 / `python_worker` 20 / `podman_host` 2） | 旧，且「31+22」的口径本身不对（应按唯一 id 算） |
| 「Tool 20」 | `tool` 表 22 行，但其中 2 行是 `rip.knowledge.stix.*`；manifest 侧 51 唯一 id | 部分吻合但含义不同（DB 行 vs manifest 数） |
| 「Skill 125」 | `skill` 表 125 | ✅ 吻合 |
| 「Knowledge 46 / Evidence 700 / Research Task 42」 | 46 / 700 / 42 | ✅ 吻合 |

**结论：旧文档的三类数字（crate 数、迁移数、manifest 数）已全部失效，三类业务表数字仍准确。F1 之后的文档引用时必须区分"代码结构数"与"业务数据数"。**

## 5. 补齐采集能力的分阶段方案（给 F2/F3 的任务输入）

| 阶段 | 动作 | 产出 | 代价 |
|---|---|---|---|
| **P1（本期可做）** | 把 `/api/metrics` 的进程内字典改为写 `api_metric` 表（保留原有内存路径做快照） | 有持久化 HTTP 耗时 | 小（1 个 handler + 1 个迁移） |
| **P2** | 给 `knowledge` 链路加耗时：新建 `retrieval_metric(retrieval_id, query_digest, backend, elapsed_ms, hit_count, created_at)` | C3 有耗时 | 小 |
| **P3** | 给 `wsw_exchange` / `wsw_repeater_send` 补 `elapsed_ms` | C5/C6 有耗时 | 小（两个 ALTER） |
| **P4** | `rip3_phase8_sqlite_compare.py` 把 `parameters` 写进报告 | 基准可复现 | 极小（3 行） |
| **P5** | 建立 `scripts/baseline_report.py`：按 §2.2/§2.3 的 SQL 出 P50/P95/P99 + error_rate，落 `docs/architecture-3.0/audit-f1/baseline/` | 一键基线 | 中 |

**P4 应最先做**——它只有 3 行，但决定了此后所有基准数据是否可信。**在 P4 完成前，任何"性能对比"结论都是不可复现的。**

## 6. 采集纪律（写成可检查的规则）

1. **不引用历史数字**。本文所有基线值标注采集时间与文件路径，F2/F3 引用时必须带 `(实测 YYYY-MM-DD, 文件)`。
2. **零数据的链路不写"基线"**，写 `blocked: 无采集点`。给假数字比给零更糟。
3. **样本 < 30 不出分位数**，只出明细（§2.2 的 `HAVING COUNT(*) >= 30`）。
4. **跨日期对比必须先核参数**。`phase8-sqlite-*.json` 在 P4 完成前不含参数，不得跨日期比。
5. **`INFRA`/`RUNNER_UNAVAILABLE` 零容忍**，不设百分比阈值，出现即告警。
6. **`/api/metrics` 永不入基线**。
