# F5-c-history · 检索历史结论

> 本稿为 REQ-2026-001-05（F5）的 c-history 交付物：本轮设计过程中检索/核实过的事实与结论，避免后续棒重复检索。

---

## 1. 已核实事实（磁盘实读，2026-12-04）

### 1.1 cargo 层「内核依赖领域包」已是 0

- F4 检查器 `scripts/arch_dep_check.py` 跑出 `rule-violations=7 carried=7`，7 条全是 `intel-db → 上层引擎` 的 `R-LAYER-DIR`，**0 条 `R-OWNER-DIR`（core→domain）**。
- 5 个 domain crate 的依赖：`rtis-kit → rtis-search`（domain 内部）、`wsw-runtime → wsw-message`（domain 内部），无 core crate 依赖它们。
- 结论：F5 要迁的不是 cargo 依赖（已干净），是**源码里硬编码的 domain 字面量**。

### 1.2 5 处源码级耦合（C-1~C-5）

| # | file:line | 事实 | 严重度 |
|---|---|---|---|
| C-1 | `crates/context-broker/src/sources/rtis.rs:114-120`（`poc search --q --limit --json`）、`:154-159`（`poc get --id --json`） | 载体**已是** Rust `rt`（rtis.rs:6 注释「2026-12-03 之前是 python3 -I rt.py，参数口径逐字不变，只换载体」）；`RtisSource::new(kit_dir)` 由调用方注入路径，非硬编码 | 低 |
| C-2 | `crates/verification-engine/src/provider.rs:111-112` | `root.join("integrations/rtis/rt.py")` + `python3`，**唯一还停在 Python 载体**的 | 中 |
| C-3 | `crates/search-engine/src/index.rs:68-82`（`poc_*` 列）、`:257-261`、`:965-990`（load_rtis_* SQL） | **直读 domain 私有表 `poc`/`k_meta` schema** | 高 |
| C-4 | `crates/agent-engine/src/bin/rp-agent.rs:319-321` | `RIP_RTIS_DIR` 缺省 `PathBuf::from("integrations/rtis")`（装配层默认值） | 低 |
| C-5 | `crates/intel-db/src/batch_review.rs:1099-1100` | `RTIS_OVERLAY_DEFAULT="integrations/rtis/curation/k_meta_overlay.json"` + `RTIS_CORPUS_DEFAULT="integrations/rtis/knowledge.db"`，`write_rtis_overlay_atomic` **core 写 domain 目录** | 高（反向数据流） |

### 1.3 C-1 载体修正（关键校准）

早前探索把 C-1 记为「路径 + 协议」双硬编码，实读后修正：**C-1 只剩协议字面量**，路径已由 `RtisSource::new(kit_dir)` 注入。真正还在 Python 载体的是 C-2。a1/a2 已据此修正。

### 1.4 V-06 四套实现的准确形态

| 实现 | 载体 | 状态 |
|---|---|---|
| Rust `rt` CLI（rtis-kit/src/bin） | Rust | 唯一保留，domain 内唯一实现 |
| `rtis-search` + `rtis-kit` crate | Rust | 保留（被 `rt` CLI 复用） |
| `workers/python/rtis_kb_worker.py` | Python | 降级适配层，到期删 |
| `integrations/rtis/rtis_kb.mjs` | Node | 降级适配层，到期删 |
| `scripts/rip_kb_search.py`（V-09） | Python | 降级别名包装，到期删 |

### 1.5 不做的事（边界，防范围蔓延）

- 不重写 Rust Core/React（计划书明示）。
- 不把 domain 的 4 个**真实能力** worker（stix_decoder/stix_interop/tls_inspect/extension_audit）当 V-06 降级对象——它们不是 RTIS 检索的四套重复。
- 不实际搬代码/删文件/写生产库——本卡是「边界 + 迁移方案」，实现在 dev 列。

---

## 2. 已排除的误判

| 误判 | 结论 |
|---|---|
| 「core 依赖 domain crate」 | 已排除：cargo 层 0 条 R-OWNER-DIR |
| 「C-1 是路径硬编码」 | 已修正：路径由调用方注入，只剩协议字面量 |
| 「grep `workspace = true` 能定位 core→domain」 | 已排除：该 grep 对 `rtis-search`（是 `rtis-kit` 子串）误报，无辨别力（详见早前探索教训） |
| 「research-engine 七能力已实现」 | 已排除：8 文件全 `//! 确定性 mock`，V-08 证实 |

---

## 3. 可复用结论（给 F6/F7）

1. **cargo 依赖检查 ≠ 语义耦合检查**：F4 的 `arch_dep_check.py` 查 Cargo.toml，F5 的 `arch_domain_coupling_check.py` 查源码字面量，两者互补，缺一不可。F6 的三条硬门禁应同时挂两个检查器。
2. **`rt` 载体已统一大半**：C-1 已在 2026-12-03 换 Rust `rt`，C-2 是唯一 Python 残留，迁移工作量比预期小。
3. **反向数据流优先修**：C-5（core 写 domain 目录）比 C-3（core 读 domain 表）更危险，迁移顺序 S1 先于 S2 的依据。
