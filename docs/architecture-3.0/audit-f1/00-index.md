# F1 架构审计与基线建立 · 交付索引（v2，2026-12-04 修订）

> 本文件是 `docs/architecture-3.0/audit-f1/` 的目录与数字唯一权威。
> **行数一律以 `wc -l docs/architecture-3.0/audit-f1/*.md` 为准**，本索引的数字由
> `verify/f1_revision_probe.py` 的 D-9 判据逐条比对，改文档不同步本文件会直接红。

## 1. 交付物清单

| 文件 | 行数 | 对应验收项 | 内容 |
|---|---|---|---|
| `01-module-inventory.md` | 129 行 | a1 模块/服务清单 | 29 cargo package / 10 Python worker 实体 / 36 可导航页面 / 34 SQLite 迁移 / 25 PG 迁移 / 51 manifest 唯一 id / `rp_server.py` 82 条 API，逐条标 L 层与归属 |
| `02-rust-python-division.md` | 125 行 | a2 Rust/Python 职责划分 | 总原则 + 5 项完全重叠 + 5 项正确分离 + rip-cli-worker 共享 shim + 调用入口矩阵 + 51 个 capability→worker→实体文件全表 |
| `03-web-entry-map.md` | 151 行 | a3 Web 入口清单 | 38 条 Route 全量明细（36 可导航页面）/ 41 个 route 文件性质 / 前后端路径交叉核对 / 鉴权实测 / §7 复核更正 |
| `04-dependency-graph.md` | 264 行 | a4 调用与依赖关系图 | 29 crate 依赖矩阵 + Tarjan 无环 + dev-dep 反向边 + V-01..V-10 违规总表 + O-02 观察项 + V-10 三类分法 |
| `05-baseline-metrics-plan.md` | 308 行 | a5 基线指标采集方案 | C1–C6 六条链路 + 采集 SQL + 阈值（C2 只出明细不出 P95）+ P1–P5 补齐路线（P4 为前置硬门槛） |
| `06-history-retrieval.md` | 95 行 | c-history 历史结论检索 | 68 篇命中，5 篇沿用、3 个历史数字推翻、L0/L1 命名冲突隔离 |
| `07-f1-product-review-ruling.md` | 218 行 | a6 的评审输入（产品侧产出，非本卡作者） | D-1..D-9 九处缺陷 + 裁决一/裁决二 |
| `07-f2-prerequisite-facts.md` | 96 行 | F2 的前置事实 | L1 裸函数零 trait / 20 个 pub trait 清单 / `cargo tree -p intel-db` 闭包 10 crate |
| `crates.json` | — | a1 机器可读 | 逐 crate 文件数/行数/依赖，与 a1 §1 零差异 |
| `baseline/phase8-sqlite-*.json` ×2 | — | a5 同参数重复实测 | 噪声 44%~45% 的原始证据 |

## 2. 本轮修订记录（D-1..D-9 逐条闭环）

| 编号 | 缺陷 | 修订 | 落点 |
|---|---|---|---|
| D-1 | a1 把 tls_inspect 写成「孤儿：manifest 指向不存在的能力」 | 删「孤儿」；改为「capability 声明数为 0，能力由 manifest input/output schema 承担」，并说明撤回原因（只按 CAPABILITIES 推断，未回读 `worker_name`） | `01-module-inventory.md` §2 表注 |
| D-2 | capability 数列 8 行错 6 行且口径未写明 | 拆成两列：`CAPABILITIES 声明数（源码实测，带行号）` + `被 manifest 引用数`；表下给两条复算命令；实测 2/5/3/1/4/0/2/0，引用数 1×7 + rip-cli 10 | `01-module-inventory.md` §2 |
| D-3 | V-12 不成立于现行代码 | 撤回 V-12（保留 `~~V-12~~` 痕迹，编号不复用）；a3 §4.1 该行改判「✅ 精确匹配 POST 创建端点」并换正确行号 9586/9605/9123/9612 | `04 §6`、`03 §4.1`、`03 §7` |
| D-4 | V-10 的「4 处」把三类混在一起 | 新增 §6.1 三类分法（①运行时字段必修 2 行 / ②仓库内 target 12 行 / ③provenance 4 行 / ④宿主依赖型 2 行需 F2 裁决） | `04 §6.1` |
| D-5 | V-05「等 4 处」与自身表矛盾；V-02 非违规却按中度进表 | V-05 改「真反向仅 1 处（tool-engine --dev--> runtime-gateway），另 3 处不构成反向」；**V-02 二选一裁定为「降为观察项 O-02」**并补 §4.0 三条判据 | `04 §2.2`、`§4.0`、`§6`、`§7` |
| D-6 | 路由数 37 与 38−Layout 口径不自洽 | 统一 **36**（38 − Layout 1 − 通配 1），写在 a1 §3 与 a3 §1/§3/§6，附三种 grep 口径为何不可靠 | `01 §3`、`03 §1`、`03 §3`、`03 §6` |
| D-7 | a5 引 `005_tool_contract.sql:34-77` | 改 **34-65**（`);` 在 65，67-70 是索引，77 属 artifact 注释块） | `05:12`、`05:78` |
| D-8 | a2 §3.3 native_rust 分布「11/5/4」且混入 frida | 改 **21 manifest / 20 唯一（/usr/bin）+ 3（target）+ 4（host-wrappers）+ 1（仓库外）= 29 manifest / 28 唯一**；注明 7z 共用；删 frida 并声明它只存在于 tool 表脏行 | `02 §3.3` |
| D-9 | 索引/卡注/评论三处行数互相矛盾 | 索引落成真实文件 `00-index.md`，行数改由 `wc -l` 复算并被探针校验，不再手写 | 本文件 |

## 3. 两个 PRD 口径的落点（产品裁决已生效）

- **裁决一（基线清单）**：`05 §2.5` 重排——C2 只登记 3 次实测明细 + 硬阈值「INFRA/RUNNER_UNAVAILABLE > 0 即告警」，**不允许出 P95/P99**（n<30）；C1/C3/C5/C6 一律 `blocked`，**不写任何耗时数字**；P4（`parameters` 写进基准报告）标为**前置硬门槛**。
- **裁决二（六条链路）**：C1 研究任务全链 / C2 工具执行（单次执行，不含排队）/ C3 知识检索 / C4 文档入库 / C5 WSW 代理 / C6 WSW Repeater；排除项 `/api/metrics`、`health_state`、`hit_count` 已在 `05 §6` 写成规则。

## 4. 给 F2 的三句话

1. **要做什么**：按 `01` 的模块表定 L1–L4 边界（29 crate + 10 worker 实体 + 36 前端页面），按 `02 §4` 的四条结论定 Rust/Python 分工，按 `04 §7` 的七条硬输入定依赖方向。
2. **不要做什么**：不要把 V-02、V-11、V-12 当现成缺陷去修；不要按「一个 worker 一个能力」判 `rip-cli-worker`（它是共享 shim，10 个 capability）；不要把 `tool` 表脏行当 manifest 证据（frida 就是反例）。
3. **风险点**：`intel-db` 一个 crate 同时是 Repository 和 Orchestrator（V-01），不拆则 L1 Knowledge Store 无处安放；`C1/C3/C5/C6` 没有采集点，任何性能对比在 P4 之前都不可复现。

## 5. 复跑

```bash
# 交付判据（产品侧探针，7 条）
python3 docs/architecture-3.0/audit-f1/verify/f1_acceptance_probe.py {a1|a2|a3|a4|a5|a6|c-history}
# 修订判据（本卡作者侧探针，逐条对 D-1..D-9）
python3 docs/architecture-3.0/audit-f1/verify/f1_revision_probe.py
```
