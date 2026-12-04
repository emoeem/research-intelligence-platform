# F5-a1 · Security Pack 范围与归属判定

> 本稿为 REQ-2026-001-05（F5 Security Pack 边界划定与渐进迁移）的 a1 交付物。
> 归属判定依据：F1 `01-module-inventory.md` 的「层归属/归属类型」表与 `04-dependency-graph.md` 的 V-06/V-07/V-08/V-09。
> 证据逐条可复核：所有 file:line 引用以磁盘实读为准（2026-12-04 复核）。

---

## 1. 结论一句话

Security Pack = **5 个 domain crate + 6 个 domain Python/Node worker + 5 处「通用内核源码级耦合」的迁出**。cargo 依赖边已为 0（F4 R-OWNER-DIR 全绿），真正要迁的是**源码里硬编码的路径/协议/schema 字面量**。

---

## 2. domain crate 清单（5 个）

归属判定已在 F1 定案（`01-module-inventory.md:13-41`），F5 只做「迁出边界」确认，不重新划归属。

| # | crate | 层 | src 行数 | 职责 | 迁出理由 |
|---|---|---|---|---|---|
| 1 | `rtis-search` | L0 | 3,356 | RTIS FTS5 检索/分词/排序/治理 | 红队知识检索是安全领域语义；与 rtis-kit/mjs/py 构成 V-06 四套实现 |
| 2 | `rtis-kit` | L4 | 10,005 | RTIS CLI 与 curate/eri/shadow/task | 红队知识库运营 CLI，安全领域专属 |
| 3 | `wsw-runtime` | L4 | 18,072 | WebSec 工作台后端（proxy/repeater/fuzzer/ws/CA） | WebSec 攻击面是安全领域；含 6 个子域 |
| 4 | `wsw-message` | L4 | 4,685 | WSW 消息/帧编解码 | wsw 域数据层，随 wsw-runtime |
| 5 | `wsw-poc` | L4 | 255 | WSW POC 片段 | 孤立的 wsw 域样本 |

**关键事实**：这 5 个 crate 的 cargo `[dependencies]` 里，**没有任何 core crate 反向依赖它们**（F4 `arch_dep_check.py` 跑出 `rule-violations=7 carried=7`，7 条全是 intel-db→上层引擎的 LAYER-DIR，0 条 R-OWNER-DIR）。cargo 层的「内核依赖领域包」已经是 0。

---

## 3. domain worker 清单（6 个）

| # | worker 文件 | 层 | 职责 | 迁出理由 |
|---|---|---|---|---|
| 1 | `workers/python/extension_audit_worker.py` | L4 | 插件安全审计 | 安全领域专属 |
| 2 | `workers/python/stix_decoder_worker.py` | L1 | STIX 解码 | STIX 是安全情报标准，领域语义 |
| 3 | `workers/python/stix_interop_worker.py` | L1 | STIX 互操作 | 同上 |
| 4 | `workers/python/tls_inspect_worker.py` | L4 | TLS 检查 | 安全领域专属 |
| 5 | `workers/python/rtis_kb_worker.py` | L4 | RTIS 知识库 worker | 红队知识库，V-06 一套 |
| 6 | `integrations/rtis/rtis_kb.mjs` | L4 | RTIS Node 引擎 | V-06 一套 |

---

## 4. 真正的泄漏：5 处「通用内核源码级耦合」

这是 F5 与 F4 的本质区别。F4 的静态检查只查 cargo `[dependencies]`（Cargo.toml），**查不到源码里的路径/协议/schema 硬编码**。逐条实读后，通用内核有 **5 处**源码级耦合：

| # | 位置（core crate） | 层 | 耦合类型 | 证据 | 严重度 |
|---|---|---|---|---|---|
| C-1 | `crates/context-broker/src/sources/rtis.rs` | L2 | 子进程 Adapter + domain CLI 协议字面量 | `poc search --q`/`poc get --id` 协议字面量（载体**已是** Rust `rt` 二进制，头注释 rtis.rs:6 记「2026-12-03 之前这里是 python3 -I rt.py，参数口径逐字不变，只换载体」；默认路径由调用方 `RtisSource::new(kit_dir)` 注入，非本文件硬编码） | 低（载体已 Rust，只差协议抽象为 ExternalKnowledgeSource 契约） |
| C-2 | `crates/verification-engine/src/provider.rs` | L2 | 子进程 Adapter + 默认路径指向 domain + Python 载体 | `from_repo_root` 硬编码 `root.join("integrations/rtis/rt.py")`（provider.rs:111）+ `python3` 载体（provider.rs:112） | 中（唯一还停在 Python 载体的；C-1 已换 Rust `rt`，本处需跟随统一载体） |
| C-3 | `crates/search-engine/src/index.rs` | L1 | **直读 domain 私有库 schema** | `load_rtis_candidate_weapons` SQL 硬编码 `poc` 表 + `k_meta` 表字段（index.rs:965-990） | **高（最硬耦合）** |
| C-4 | `crates/agent-engine/src/bin/rp-agent.rs` | L3 | 装配时注入 domain 源 | `RIP_RTIS_DIR` 默认 `integrations/rtis` + `RtisSource::new(rtis_dir)`（rp-agent.rs:317-325） | 低（装配层，随 C-1 迁移） |
| C-5 | `crates/intel-db/src/batch_review.rs` | L1 | **通用内核写 domain 目录** | `RTIS_OVERLAY_DEFAULT = "integrations/rtis/curation/k_meta_overlay.json"` + `write_rtis_overlay_atomic` 写 domain 目录（batch_review.rs:1100-1101） | **高（反向数据流）** |

### 4.1 五处耦合的共同特征

- **都不是 cargo 依赖**：所以 F4 `arch_dep_check.py` 查不出来，需要 F5 自己的 `arch_domain_coupling_check.py`（a4 交付物）。
- **2 处是子进程 Adapter**（C-1/C-2）：已经 transport 解耦（子进程 + JSON），只差「默认路径注入」与「协议抽象为公开契约」。
- **3 处是直读/直写 domain 私有数据**（C-3/C-4/C-5）：这是真正的「直接依赖」，必须消除。
- **C-5 是反向数据流**：通用内核（intel-db）往 domain 目录（integrations/rtis/curation/）写 overlay，方向反了——应由 domain 自己管理 curation，core 只读 domain 通过公开契约导出的产物。

### 4.2 逐条归属判定（迁出/适配/保留）

| # | 判定 | 迁移后形态 |
|---|---|---|
| C-1 | **迁到适配层**：`RtisSource` 是「红队知识检索」这一通用能力的适配器，保留在 core。载体已是 Rust `rt`（不用改），本期只需①协议抽象为「外部知识源检索」契约（search/expand 语义），RTIS 的 `poc search/get` 只是该契约的一个实现②默认路径不在 core 内硬编码（已由调用方 `RtisSource::new(kit_dir)` 注入，符合预期） | core 里不出现 `poc search`/`poc get` 协议字面量 |
| C-2 | **迁到适配层**：同 C-1，`rt.py` 路径改为环境变量 `RIP_RTIS_DIR`，`rt.py` 改为 `rt` 二进制（与 C-1 统一载体，消除 `python3` 依赖） | core 里不出现 `integrations/rtis/rt.py` 字面量 |
| C-3 | **迁出直读**：`load_rtis_candidate_weapons`/`load_rtis_curated_pocs` 的 SQL 直读 domain 私有表 schema。改为：domain 侧（rtis-kit）新增「索引导出」能力，产出**中性索引文件**（JSON/parquet），core 只读这个中性文件，不读 `poc`/`k_meta` 表 | core 里不出现 `poc`/`k_meta` 表名 |
| C-4 | **随 C-1 迁移**：`RtisSource` 已经是适配器，装配点（rp-agent）不再硬编码默认 `integrations/rtis`，改读环境变量，缺省不激活 | core 里不出现 `integrations/rtis` 默认路径 |
| C-5 | **迁出写操作**：`write_rtis_overlay_atomic` 从 intel-db 迁到 rtis-kit（domain 自己管理 curation overlay），core 只读 domain 导出的 overlay（读也走 C-3 的中性索引） | core 里不出现 `curation/k_meta_overlay.json` 写路径 |

---

## 5. 数据归属（与 F2 a3 矩阵对齐）

Security Pack 迁出后，数据归属不变，仍按 F2 的 `13-l1-data-ownership-matrix.md` 唯一归属：

| 数据 | 归属方 | 本期动作 |
|---|---|---|
| `knowledge.db`（`poc`/`k_meta` 等表） | **rtis-kit（domain）** | 不变，仍是 domain 私有库；core 不再直读其表 schema，改读 domain 导出的中性索引 |
| `curation/k_meta_overlay.json` | **rtis-kit（domain）** | 写入权从 intel-db 迁回 domain；core 只读导出产物 |
| `platform.db`（运营核） | database（core） | 不变 |
| PG `knowledge_cards` 等 | intel-db（core） | 不变，与 Security Pack 无直接关系 |

**无新增写入方，无数据迁移**——本卡是「边界划定 + 迁移方案」，不实际搬数据（本期不做重写系统）。

---

## 6. V-06/V-07/V-08/V-09 四类重叠的裁决（承接 F1）

F1 `04-dependency-graph.md:237-240` 把这四条挂在 F5 处理，本稿裁决如下：

| 编号 | 内容 | 裁决 |
|---|---|---|
| V-06 | RTIS 检索四套实现（Rust CLI `rt` / Rust crate `rtis-search`+`rtis-kit` / Python `rtis_kb_worker.py` / Node `rtis_kb.mjs`） | **保留 Rust 一套为 domain 内唯一实现**（`rt` CLI + rtis-search + rtis-kit）；Python worker 与 Node mjs 降级为**兼容适配层**（对外契约不变，内部转发到 Rust），随 a5 移除计划到期删除 |
| V-07 | 注册断层：51 id 中 49 未入库 | 不在 F5 范围，F3（t-076c1b5d）处理；本稿只确认「Security Pack 的能力仍走 L2 统一注册面」 |
| V-08 | research-engine 七能力全 mock | 已在 `07-research-engine-audit.md` 覆盖，**保留 mock 为契约占位**，不在本期实现真实逻辑（本期不做 L3 实现） |
| V-09 | 检索 Rust/Python 双实现（`scripts/rip_kb_search.py` vs `search-engine`） | 归入 V-06 一并裁决：domain 内唯一实现是 Rust `rt`，`rip_kb_search.py` 降为适配层，到期删除 |

---

## 7. 给下一棒的边界声明

- 本稿只做**边界划定与归属判定**，不实际搬代码、不删文件、不写生产库。
- 5 处耦合的**逐字证据**（file:line）见本稿 §4，全部经磁盘实读，未抄历史。
- a4 的机器验证（`arch_domain_coupling_check.py`）以本稿 §4 的 5 处耦合为**挂账基线**，迁移完成后应降为 0 处。
- 迁移方案（适配层位置/双跑开关/切换条件/版本周期）见 `02-migration-plan.md`（a2）。
- 双跑一致性判据与对比命令见 `03-dual-run-consistency.md`（a3）。
