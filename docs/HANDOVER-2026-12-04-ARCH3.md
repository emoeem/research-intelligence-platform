# 交接文档 · RIP Architecture 3.0 + 六项遗留修复

**初版**：2026-12-04　**最后更新**：2026-12-05
**仓库**：`/media/emo/code/pensting/rip-core`
**remote origin**：`https://github.com/emoeem/rip-core.git`（2026-12-05 由 research-intelligence-platform 改名）
**当前 HEAD**：`3835d484`（本地 `main`）
**origin/main**：`3835d484`
**本地领先 origin**：**0**（已推送）

> 本文档所有数字均为本机实测（命令与输出见各节）。接手后如发现与本机不符，**以你的实测为准**，并把差异补到 §13「实测更正」。
>
> **2026-12-05 更新说明**：初版写于改造进行中，当时 §4（红面）/§5（item5 未做）/§7（未推送、命名待拍板）
> 都是待办状态。此后 rtk 收尾、browser 修复、推送、ADR-001 命名、item5 五步迁移全部完成，
> 这几章已按**实际完成情况**改写。文档现在是"做过什么 + 为什么这么做"的记录，不是待办清单。

---

## 0. 三十秒速览

| 项 | 状态 |
|---|---|
| REQ-2026-001（架构 3.0 七张卡 F1–F7） | **10 张卡全部 done**，需求已**人工**签字，`gate.ready=true`，`progress=100` |
| 七卡交付物 | 全部落盘 **且已合入 main** |
| 六项遗留修复 | **6 项全部完成**（item1/2/3/4/5/6） |
| 8 个任务分支 | **全部已合入 main**（各分支 `main..branch` 独有提交 = 0） |
| 推送 GitHub | **已完成**，`origin/main = main`，领先 0 |
| 全量 `cargo test` | **全绿**（244 套件 / 0 failed） |
| CI（GitHub Actions） | **全绿**：run `47479612681` 8 个 job 全 success（2026-12-05） |
| 四道门禁 | **全 PASS**（契约 / 依赖方向 / 单模块构建 / 命名规范） |
| 域耦合（item5 验收判据） | **violations=0**（曾 5 条） |
| 仓库名/平台名区分 | **已完成**：ADR-001 + GitHub 仓库改名 `rip-core` + 本地目录改名 + Studio 项目名对齐 |

**一句话**：架构 3.0 的七张卡、六项遗留、推送、命名全部收口，CI 八 job 全绿。仓库当前绿且已推送；真实数据通路与真实 HTTP 服务各验过一次（见 §12），唯一未验的是 PG 情报核通道（本机未起 PG）。

---

## 1. 先能跑起来（接手第一件事）

```bash
cd /media/emo/code/pensting/rip-core        # 2026-12-05 由 research-platform 改名

# 重要：所有 cargo 命令都必须带 CARGO_TARGET_DIR 指向主仓 target。
# 否则每个 worktree 都要重新编 20G。
export CARGO_TARGET_DIR=/media/emo/code/pensting/rip-core/target

cargo build --offline --workspace

# 四道门禁（架构 3.0 的核心产物）
python3 scripts/verify_gates.py
#   期望 [PASS]×4；当前 4×PASS（含门禁4 命名规范，ADR-001）

# 依赖方向（门禁2 内部调用）
python3 scripts/arch_dep_check.py
#   实测：rule-violations=0 carried=0 new=0 stale-baseline=0 stale-contract=0  exit 0

# 域耦合（item5 的验收判据，现已归零）
python3 scripts/arch_domain_coupling_check.py
#   实测：violations=0 data_errors=0  exit 0

# 全量回归
cargo test --offline --workspace --no-fail-fast   # 全绿 244 套件 / 0 failed
python3 -m unittest discover -s workers/python/tests -v          # 256 tests OK, skip 30
cd web && npm run typecheck && npm run test                       # typecheck OK / vitest 162 passed
```

**环境事实（实测）**：

| 项 | 值 |
|---|---|
| rustc / cargo | **1.99.1**（`rust-toolchain.toml` 钉死） |
| 离构建 | `.cargo/config.toml` 用 `vendor/`（510 包） |
| workspace crate 数 | **31**（`ls -d crates/*/ \| wc -l`） |
| `layers.json` 里的 crate 条目 | **32** —— 多出的 1 个是 `rp-eri-parity`，它在 `tests/` 下不在 `crates/` 下。`arch_dep_check.py` 按 `layers.json` 走，所以看到 32 是正常的，**不要以为是漏了一个 crate** |
| `manifests/tools/` | **45 JSON + 17 YAML**（17 对孪生，唯一 YAML-only 是 `rip.http.tls_inspect`） |
| `migrations/` | **36** SQL（001–036） |
| `migrations_pg/` | **25** SQL |
| `scripts/` | 37 个文件，关键见 §8 |

---

## 2. 这一轮做了什么（按交付物）

### 2.1 REQ-2026-001 七张卡（Studio 看板 `req-21909a`）

看板实测最终态：

```
byStatus: { done: 10 }（7 requirement + 3 bug）
checklist: 49/49
cases: total 46 = pass 41 / fail 0 / pending 5
matrix: points 7, coveredPoints 7, coverageRate 100, unmappedCases 全 0~6
signoff: { by: "超管 admin", actorKind: "human", note: "同意" }
gate: ready=true, blockers=[]
progress: 100, derived=delivered
```

| 卡 | 主题 | 产物落点 | main 合并提交 |
|---|---|---|---|
| F1 `t-9264498d` | 架构审计与基线 | `docs/architecture-3.0/audit-f1/`（9 份 md + `baseline/` + `crates.json` + `verify/`） | 无（整目录仍在 `??` 未跟踪，见 §4.4） |
| F2 `t-ed35592f` | L1 十模块接口契约 | `crates/knowledge-contracts/`（10 契约 md + trait + check_contracts）+ `docs/architecture-3.0/13-l1-data-ownership-matrix.md` | `e6100d2c` |
| F3 `t-076c1b5d` | L2 统一注册机制 | `crates/registry-plane/`（`src/` 7 模块 + `connector/` + `bin/rp-registry`，`tests/` 4 个）+ `migrations/035,036` | `8ae158fa` |
| F4 `t-dd019cf5` | 依赖方向约束 | `scripts/arch_dep_check.py` + `docs/architecture-3.0/audit-f4/{layers.json,dependency-baseline.json}` | `cd13302f` |
| F5 `t-750dc072` | Security Pack 边界与迁移方案 | `docs/architecture-3.0/audit-f5/`（6 文件）+ `scripts/arch_domain_coupling_check.py` | `ab12a9d6` |
| F6 `t-c6941ae6` | 三条硬门禁 | `scripts/verify_gates.py` + `.github/workflows/ci.yml` | `73bf27ea` |
| F7 `t-820e7c04` | 不倒退判据与回归 | `docs/architecture-3.0/audit-f7/`（5 文件）+ `scripts/f7_migration_rollback_verify.sh` | `c9e2ca31` |

**3 张缺陷卡**（`BUG-001` `t-12a7a45e` / `BUG-002` `t-8c0b62d0` / `BUG-003` `t-dc699069`）全部 `done`，**性质都是测试资产假失败，产品代码无缺陷**。详见 §4.5，不要重复排查。

### 2.2 六项遗留修复

裁决文档：`docs/architecture-3.0/audit-f8/six-legacy-rulings.md`（未跟踪，需提交）

| # | 遗留项 | 状态 | 提交 |
|---|---|---|---|
| item1 | V-01：`intel-db` 反向依赖 7 个上层引擎 | ✅ 完成 | `baa1d715` → `1a4f6ea0` → `402b64b2` → `70fb553c` |
| item2 | SQLite/PG 双核归属口径 | ✅ 裁决完成 | 裁决文档 |
| item3 | F3 的 R3（workflow 整数版本）/ R4（20 行脏数据） | ✅ 裁决完成 | 裁决文档 |
| item4 | 全仓 6 份 `sha256_hex` 统一 | ✅ 完成 | `770524e9` |
| item5 | Security Pack 5 处源码级耦合 C-1~C-5 | ✅ 完成（5→0） | `9cc1a074` → `257bc554` → `0c077085` → `00615426` → `b16653f5`（+`2115abc7` 部署侧补 env） |
| item6 | 6 个功能点无通过的用例覆盖 | ✅ 完成 | 看板 acceptanceId 已挂满，matrix 100% |

---

## 3. item1（V-01）改了什么 —— 本轮最大重构，必须理解

### 3.1 问题

`crates/intel-db/Cargo.toml` 的 **`[dependencies]`（不是 dev-dependencies）** 反向依赖 7 个上层引擎：
`tool-engine` / `tool-registry` / `runtime-gateway` / `document-router` / `report-engine` / `research-engine` / `verification-engine`。

存储层依赖编排层 —— 分层倒置，也是 `cargo tree -p intel-db` 传递闭包 10 个 crate、改一行要全量重编的根因。

### 3.2 四个阶段（逐阶段独立可回滚）

#### 阶段 A —— 校验器下沉（`baa1d715`）

`tool-registry/src/jsonschema_lite.rs`（93 行，`validate_instance` / `check_schema_document` 两个函数）整体下沉到 `crates/database`（深度 0 基础设施）。

- `tool-registry` 保留出口：`pub use database::jsonschema_lite::{check_schema_document, validate_instance};` → **跨 crate 调用点零改动**
- `report-engine` 因此**可以摘掉对 tool-registry 的依赖**（它依赖 tool-registry 的唯一理由就是 jsonschema_lite）
- `intel-db/src/ir.rs:163` 改指 `database::jsonschema_lite`

#### 阶段 B —— 哈希下沉（`1a4f6ea0`）

`intel-db/src/search_cache.rs:44` 从 `tool_registry::hash::sha256_hex` → `database::hash::sha256_hex`。

#### 阶段 C —— 写前校验上移（`402b64b2`）⚠️ **有行为变化**

`report_repo.rs:58` 和 `maintenance.rs:97` 原本在**纯仓储层**调 `report_engine::validate_ir()`（写库前 schema 校验）。
现改为在调用面 `bin/rp-report.rs:367` 校验，仓储层不再依赖渲染引擎。

**副作用（必读）**：`report_repo::store_report()` 现在**不做** `report_ir` 校验。
- 现有调用方仅 `bin/rp-report.rs` + 3 个测试（都已确认先校验或数据合法）
- **任何新调用方必须先 `report_engine::validate_ir(...)` 再 `store_report(...)`**
- 更稳的做法：把校验做成 `StoreReportInput` 的 newtype 约束。见 §6 R3。

#### 阶段 D —— 编排层拆分（`70fb553c`，最大一刀）

新建 `crates/knowledge-orchestrator`，`git mv` 走 7 源 + 5 bin + 9 测试：

```
移出 intel-db →
  src/parser.rs  embed_worker.rs  gov_worker.rs  search.rs
      run_manifest.rs  candidate_semantic.rs  bench.rs
  src/bin/rp-doc.rs  rp-report.rs  rp-manifest.rs  rp-kc.rs  rp-ingest.rs
  tests/{gov_dedup,gov_semantic,parser_pipeline,publication_replay,
         report_generation_e2e,rp_manifest_cli,rp_report_cli,
         run_manifest,search_hybrid}.rs

intel-db 剩（13 src + 4 bin）→
  src/batch_review.rs  card_repo.rs  commit.rs  document_repo.rs
      ingestion.rs  ir.rs  knowledge_graph.rs  lib.rs  maintenance.rs
      object_store.rs  report_repo.rs  run_pins.rs  search_cache.rs
  src/bin/rp-batch-review.rs  rp-db-migrate.rs  rp-skill-map.rs  rp-skill-ref-map.rs
```

连带改动：
- `intel-db/Cargo.toml` 删 7 个引擎依赖 + 删 5 个 `[[bin]]`
- `intel-db/src/ingestion.rs:174` `pub(crate) fn valid_source_id` → `pub fn`（跨 crate 需要）
- `unified-search` 重定向到 `knowledge_orchestrator`：
  - `crates/unified-search/src/lib.rs:11-14`
  - `crates/unified-search/src/bin/rp-search-unified.rs:91`
- ⚠️ **bin 里不能用 `crate::`，必须用库名 `knowledge_orchestrator::`**

### 3.3 可复核的验收

```bash
cargo tree -p intel-db --depth 1
# 现只剩：database domain pgvector postgres r2d2 r2d2_postgres
#          refinery regex serde serde_json serde_yaml_ng sha2
# 7 个上层引擎全部消失

python3 scripts/arch_dep_check.py
# baseline 8 → 7 → 0 条，exit 0
```

### 3.4 item4（sha256 统一）的落点

唯一实现落在 `crates/database/src/hash.rs`：

```rust
pub fn sha256_hex(data: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(data))
}
```

- 5 处引用方全部改为转发/删除：`tool-registry/src/hash.rs`（保留出口转发，~100 调用点零改动）、`intel-db` 3 处、`wsw-message/src/cas.rs`、`resource-engine/src/sqlite.rs`
- **排除了** `rtis-kit/src/curation.rs:912` —— 它的签名是 `fn sha256_hex(path: &Path) -> Result<String, String>`，是**路径哈希**不是字节哈希
- 顺带删掉 `resource-engine` 对 `tool-registry` 的依赖边

---

## 4. 曾经的红面（2026-12-05 已全部修复，留作判例）

> 这一章记录的是**已修复**的四个红面。留着它的价值不在「还要做什么」，而在
> 「下次再看见同样的现象，知道根因在哪、别重复排查」。

### 4.1 `tool-registry` 红：rtk 五工具下线半成品 —— 已修复

**当时现象**：

```
cargo test -p tool-registry --test first_batch_b3b4
→ b4_five_rtk_manifests_pass_nine_checks_and_register ... FAILED
  Os { code: 2, kind: NotFound }        # load_manifest 读不到已删的 manifest
```

**根因**：产品决策整体下线 5 个 `rip.evidence.rtk.*` 授权台账工具，manifest 与
内核分支已删，但测试还在断言「这 5 个 manifest 存在且通过九项校验」。

**修法（`b5d33dfa`）**：删该用例，**不做「改个数字继续绿」**——被验实体不存在了，
用例就该消失。文件头 `//!` 写明「B4 已撤回」与取代验收面（九项校验单测 + 15 个
宿主原生工具的 `rp-tool register` 实跑）。同时清掉 `structured_output.rs` 的 4 个
rtk 死分支与 `Rejection::MissingAuthorization` 变体。

**配套的关键一步**：新增 `every_tool_node_references_an_existing_manifest()`
（`crates/workflow-engine/tests/p5_9a_templates.rs`）—— 装载门只校验结构与 schema，
**不校验 tool_id 在不在仓里**，所以模板指向已删工具时装载测试仍全绿、运行时才炸。
这条门把那个缺口补上了（负控：把 tool_id 改成已删 id → 立即报
`模板引用了不存在的 Manifest（装载门不查 tool_id 存在性，运行时才会炸）`）。

### 4.2 `wsw-runtime` browser 测试 3 红 —— 已修复

**当时现象**：

```
browser_capture_four_modes_and_six_id_chain FAILED
   assertion `left == right` failed: viewport: 真捕获 SUCCEEDED   left: "FAILED"
   error: workspace create failed: Read-only file system (os error 30)
```

**根因**：不是浏览器的问题。`NativeRustConfig::default()` 的 `workspace_root` 是
`$HOME/rip-runtime/workspaces`（`native_rust.rs:160`），而沙箱里 `/home/emo` 只读，
`create_dir_all` 抛 EROFS。

**修法（`87138aa3`）**：加 `test_adapter_config(tag)`，把 `workspace_root` 钉到
`std::env::temp_dir()`；两处用例用它替换 `Default::default()`。**没有 `#[ignore]`**，
也没有改断言放松标准。

### 4.3 门禁 3 红 —— 随 §4.1 一起转绿

门禁 3 报的就是 §4.1 那条 `first_batch_b3b4`。这恰好证明了门禁的价值：它抓到的
是真实的测试套件破损，不是环境噪声。

### 4.4 未跟踪目录 —— 已提交 / 已忽略

| 路径 | 处置 |
|---|---|
| `docs/architecture-3.0/audit-f1/`（9 份 md + `verify/`） | 已提交 |
| `docs/architecture-3.0/audit-f8/`（六项裁决 + item1 拆分方案） | 已提交 |
| `tools/host-wrappers/*.sh`（4 个） | 已提交（§6 R5） |
| `runs/`、`target-wt/` | 已加 `.gitignore` |

### 4.5 BUG-001/002/003 定性（别重复排查）

| 卡 | 现象 | 真实根因 |
|---|---|---|
| BUG-001 `t-12a7a45e` | F3 a4 探针红 | `f3_acceptance_probe.py:361` 断言「register 成功但 audit_event 不变」。但 035/036 迁移落地后 `rp-tool register` 会自动 migrate，036 触发器 `trg_tool_version_insert` 开火使 audit 1→2。断言过期。已改自洽判定（方案留痕缺口 + register 后 audit 增加） |
| BUG-002 `t-8c0b62d0` | F3 全量探针红 | 与 BUG-001 同根因 |
| BUG-003 `t-dc699069` | F7 回归用例 exit 127 | 来源用例 `c-eea76f` 的 `command` 字段塞的是**验收描述文字**（"现有主干功能全量回归通过：cargo test..."）而非可执行命令，`/bin/sh` 拿去跑报 127。已删该用例并补可执行 grep 版 |

**共同教训**：这三张都是**测试资产过期**，不是产品缺陷。判据是「跑一遍看断言
在证明什么」——断言的对象若已不存在（迁移落地、字段改名、工具下线），修判据本身，
不要为了让红灯变绿而放松阈值。

---

## 5. item5：Security Pack 5 处耦合迁移（**已全部完成，5 → 0**）

> 这一章从「待办清单」改写成了「已完成的迁移记录」。留着的理由：五步各自解决的是
> **不同性质**的耦合，下次 Core 又长出对某个 domain 的依赖时，先看这里判断属于哪一类。

### 5.1 验收判据（现在应是绿的）

```bash
python3 scripts/arch_domain_coupling_check.py
# 当前实测：
[DC-C1] OK: crates/context-broker/src/sources/rtis.rs    (0 命中)
[DC-C2] OK: crates/verification-engine/src/provider.rs   (0 命中)
[DC-C3] OK: crates/search-engine/src/index.rs            (0 命中)
[DC-C4] OK: crates/agent-engine/src/bin/rp-agent.rs      (0 命中)
[DC-C5] OK: crates/intel-db/src/batch_review.rs          (0 命中)

arch_domain_coupling_check: violations=0 data_errors=0     # exit 0
```

挂账基线：`docs/architecture-3.0/audit-f5/coupling-baseline.json` —— **五条的 `patterns`
全部保留**，只把 `disposition` 改成「已消除」。这是刻意的：它现在不是「待办清单」，
而是**防复发闸**。谁把字面量写回去，检查器立刻变红。

### 5.2 五处耦合原本是什么（改造前的样子）

| 编号 | 文件 | 耦合的实质 | 严重度 |
|---|---|---|---|
| **C-1** | `crates/context-broker/src/sources/rtis.rs` | 内核**认识 RTIS 的命令行协议**（`poc search --q --limit --json` / `poc get --id --json`），协议一改内核就得跟着发版 | 低 |
| **C-2** | `crates/verification-engine/src/provider.rs` | 内核**认识解释器和脚本名**（`python3` + `integrations/rtis/rt.py`） | 中 |
| **C-3** | `crates/search-engine/src/index.rs` | 内核**直读 domain 私有表**（`FROM poc` / `JOIN k_meta`，还先探 `sqlite_master`）—— 表结构一改检索就静默失效 | **高** |
| **C-4** | `crates/agent-engine/src/bin/rp-agent.rs` | 内核**替部署方决定 kit 装在哪**（`RIP_RTIS_DIR` 缺省 `integrations/rtis`） | 低 |
| **C-5** | `crates/intel-db/src/batch_review.rs` | 内核**写 domain 目录**（`write_rtis_overlay_atomic` 写 `integrations/rtis/curation/k_meta_overlay.json`）—— 唯一的反向数据流 | **高** |

### 5.3 五步怎么做的（按危害倒序，各自独立提交）

| 步 | 目标 | 做法 | 提交 |
|---|---|---|---|
| **S1** | C-5 | 删掉 `RTIS_OVERLAY_DEFAULT` / `RTIS_CORPUS_DEFAULT` 两个硬编码常量，改为 `overlay_path()` / `corpus_path()` 从 `RP_SEARCH_CURATION_OVERLAY` 或 `RIP_DOMAIN_EXPORT/rtis/{k_meta_overlay.json,knowledge.db}` 解析；两者都缺时返回**可读的** `Invalid` 错误而不是猜路径。`write_rtis_overlay_atomic` 改名 `write_overlay_atomic`，doc 写明「写的是调用方指定的路径，core 不拥有点位，只执行写入」 | `9cc1a074` |
| **S2** | C-3 | **domain 侧**新增 `crates/rtis-kit/src/export.rs`（`EXPORT_SCHEMA_VERSION=1` + `EXPORT_FIELDS` 17 项白名单 + `export_index` / `export_index_to_path` 原子写）与 `rt poc export-index --out` 子命令；**core 侧**新增 `crates/search-engine/src/neutral.rs`（`NeutralPoc` / `NeutralExport` / `parse_export` / `load_export`，版本不匹配即报「需重新导出」）；`index.rs` 四个构造签名 `rtis: &Pool` → `export_path: &Path`，两个加载器改吃 `&NeutralExport`，删掉 `FROM poc` / `JOIN k_meta` / `sqlite_master` 探测 | `257bc554` |
| **S3** | C-1 | domain 提供 `integrations/rtis/adapter.json` 描述协议（argv 模板 + 字段映射）；core 用 `parse_protocol` 读它，`RtisProtocol` 九个字段全来自描述；缺描述或版本不认识 → `RtisStatus::Unavailable` 降级，**不猜默认子命令** | `0c077085` |
| **S4** | C-2 | `RtisPocProvider { rt_py, python }` → `{ bin }`，只留一个可执行路径；`run_json` 直接 `Command::new(&self.bin)`；测试桩从「写 .py 用 python3 跑」改为「写脚本 + chmod 0755」（Provider 只认可执行文件，不置位测的是 OS 的 EACCES 而不是契约） | `00615426` |
| **S5** | C-4 | 新增 `kit_dir_from_env()`：只认 `RIP_RTIS_DIR` 且要求目录真实存在，**无默认值**；`rp-agent` / `rp-context` 两个装配点改 match，`None` 打一行「未设置：domain 未安装」后跳过 | `b16653f5` |

**S5 的必要配套**（`2115abc7`）：去掉默认值意味着部署侧必须显式给。`apps/server/rp_mcp_launch.sh`
补了 `export RIP_RTIS_DIR="${REPO}/integrations/rtis"`，与既有 `RP_RTIS_POCS_ROOT` /
`RP_RTIS_KB_DB` 放在一起。**漏这一步的后果是线上静默丢 RTIS 只读源** —— 部署清单里凡是
新增「无默认值」的环境变量，都要在同一次改动里补上启动器。

### 5.4 每一步怎么自证（这套做法可复用）

不是「改完跑个测试绿了就完」，五步都做了同一件事：**写一个负控**。做法是把旧字面量
临时写回去，确认检查器**重新变红**，再还原确认归零。

```bash
# 例：S4 的负控
cp crates/verification-engine/src/provider.rs /tmp/bak
# 手工写回 "integrations/rtis/rt.py" 与 "python3".to_owned()
python3 scripts/arch_domain_coupling_check.py   # → [DC-C2] VIOLATION, violations=1
cp /tmp/bak crates/verification-engine/src/provider.rs
python3 scripts/arch_domain_coupling_check.py   # → violations=0
```

没有负控，「检查器变绿」可能只是**检查器本身失效了**（pattern 写错、路径写错、
基线读不到）。这也是 DC-C3 一开始把 `sqlite_master` 加进 pattern 时的教训：它误伤了
内核自有库的五处表存在性探测，violations 反而从 2 升到 4 —— 检查器的每条 pattern
都要问「它在正常代码里会不会误报」。

### 5.5 与 item1 的交叉点

- **C-5 在 `intel-db/src/batch_review.rs`** —— item1 拆分时判定它「零 `crate::` 内部引用」，
  保留在 intel-db 未搬走。S1 因此是在 `batch_review` 内部改，不是搬模块。
- **C-2 在 `verification-engine`** —— 与 C-1 的 `rt` 载体统一是同一条线，S4 必须跟在 S3 后面
  做（S3 先把「内核认识协议」消掉，S4 才能把「内核认识解释器」一起消掉）。

### 5.6 还剩什么（不在本项范围）

- `RIP_DUAL_RUN` 双跑开关**没有实现**。它是 `02-migration-plan.md` 里为「新旧两路并行比对」
  准备的安全网，本次直接一步切换（因为 S1/S2 都做了负控 + 全量回归）。若要上生产，
  建议按 `03-dual-run-consistency.md` 补一轮真实数据双跑。
- `crates/domain-ports/` 契约 crate **没有建**。方案里它是「把 `ExternalKnowledgeSource` /
  `PocReferenceProvider` 抽成 trait」的理想形态；实际做法是**协议外置到 `adapter.json`**
  （S3）+ 中性导出（S2），效果等价且改动更小。真要引入多套 domain 实现时再抽 trait。

---

## 6. 雷区（全部踩过，别重复）

### R1 `git add -A` 会毁掉索引

`.agents/worktrees/` 下有 **8 个内嵌 git 仓库**。`git add -A` 会把它们加进索引（git 警告「正在添加嵌入式 git 仓库」），并卡住 60s+ 转后台。

```bash
# 只走显式路径
git add crates/ scripts/ docs/ manifests/ workflows/

# 已经污染了就先清
rm -f .git/index.lock      # 先确认没有别的 git 进程
git reset
```

`.gitignore` 已含 `.agents/`，但**已进索引的仍要手动 reset**。

### R2 `apply_patch` / `write` 的路径基准是 Session 工作目录，不是 bash cwd

Session cwd = `/media/emo/code/pensting`，仓库在 `rip-core/` 子目录。
写 `*** Add File: crates/xxx` 会落到 `/media/emo/code/pensting/crates/xxx`（**错的**）。
**必须写 `rip-core/crates/xxx`**。

### R3 `store_report` 不再校验 `report_ir`（item1 阶段 C 的副作用）

见 §3.2 阶段 C。新增调用方必须先 `report_engine::validate_ir(...)`。
更稳的改法：把 `store_report` 的入参改成 newtype（`ValidatedReportIr`），让类型系统兜住。

### R4 workflow 模板指向已下线工具

见 §4.1「模板问题」。**别只看测试绿就以为没事。**

### R5 `tools/host-wrappers/*.sh` 未入库但被 4 个 manifest 引用

```
manifests/tools/rip.web.dirsearch.json → /media/.../rip-core/tools/host-wrappers/dirsearch.sh
manifests/tools/rip.web.nikto.json     → .../nikto.sh
manifests/tools/rip.web.sqlmap.json    → .../sqlmap.sh
manifests/tools/rip.web.zap.json       → .../zap-baseline.sh
```

两个问题：
1. **4 个 `.sh` 完全未跟踪**（`git ls-files tools/` = 0）→ 换机器 / CI 上这 4 个工具直接不可用
2. **`runtime.binary` 写死宿主机绝对路径** → 这正是 F1 审计 D-4 指出的同类问题

全仓共 **8 个绝对路径 binary**（4 个新的 + `rip.knowledge.document.fetch.json`→`target/release/rp-knowledge-fetch`、`rip.knowledge.source.sync.json`→`target/release/rp-plugin`、`rip.security.semgrep.python.json`→`target/debug/rip-semgrep-guard`、`rip.wsw.browser.json`→`/home/emo/rt3-target/release/rp-wsw-browser`）。

**建议**：`runtime.binary` 改仓库相对路径，由 adapter 侧做仓库根解析。**但这是既成惯例（旧 manifest 也这样），改它是一次独立的小重构，不要和 rtk 下线混在一个提交里。**

### R6 F3 的 a3 判据只看**已提交内容**

`crates/registry-plane/tests/kernel_zero_touch.rs` 用 **blob 快照比对**（基线 `docs/architecture-3.0/audit-f3/kernel-src-baseline.json`，90 个 `.rs` 的 sha）。
→ 改工作区文件**不会**让它红。做负控必须改基线文件或真的 commit。
→ 变更内核 crate 的 `src/` 后必须重新生成基线，否则测试红（这是设计意图）。

### R7 `include_str!` 的文档改动不触发重编译

`knowledge-contracts` 的 `contracts/*.md` 通过 `include_str!` 内嵌。改 md 后 cargo **不会**重编（mtime 未变）。
做契约漂移正控/负控时**必须 `touch crates/knowledge-contracts/src/lib.rs`**。

### R8 纯净退出码要这样取

```bash
# 错：拿到 tail 的退出码，恒 0
python3 scripts/verify_gates.py 2>&1 | tail -5; echo $?

# 对
python3 scripts/verify_gates.py >/dev/null 2>&1; echo $?
```

### R9 禁止的操作

仓库有大量既有未提交改动（§4.4）。**全程禁止** `git reset` / `git checkout -- .` / `git clean` / `git stash` / `git rebase`。
只允许增量修改 + 显式路径提交。

### R10 生产库只读

`migrations/platform*.db`、`apps/server/rp.db`、`integrations/rtis/knowledge.db` 一律 `?mode=ro` 打开，不写、不 commit 含凭据的副本。

---

## 7. 用户明确要求的两件事（**都已完成**）

### 7.1 推送到 GitHub —— 已完成

```bash
cd /media/emo/code/pensting/rip-core
git -c credential.helper='!gh auth git-credential' \
    push https://github.com/emoeem/rip-core.git main
# 97e71451..3835d484  main -> main
git rev-list --count origin/main..main      # → 0
```

**SSH 是坏的，别浪费时间排查**：`Bad owner or permissions on
/etc/ssh/ssh_config.d/20-systemd-ssh-proxy.conf`。用 https + gh 凭据助手即可：

```bash
git -c credential.helper='!gh auth git-credential' push <https-url> main
```

CI 会跑 `.github/workflows/ci.yml`（8 个 job：postgres / rust / parity / python-workers /
browser / security / performance-smoke / web）。推送后 origin/main 与 main 一致，领先 0。

### 7.2 仓库名 / 平台名与项目区分开 —— 已完成（ADR-001）

用户原话（逐字）：

> 「我因为要模块化，所以项目的仓库的名字和对应的平台需要区别开啊，这样才方便对每一个项目分别进行管理」

**做了什么**（`docs/adr/ADR-001-naming-and-modular-repos.md`）：

| 层 | 命名式 | 落地 |
|---|---|---|
| 产品族 | `rip` | 全局唯一，manifest 命名空间 |
| 代码仓库 | `rip-<角色>` | GitHub 已改名 `emoeem/rip-core` |
| 平台实例 | `rip-platform-<环境>` | Studio 项目 name 已改 `rip-core`（内部 id 仍是 `research-platform`，为了不切断与既有 10 张卡的关联） |

**`rp` 正式废止**：只作为历史二进制名存在（28 个 `rp-*` 不重命名——被
manifests / scripts / systemd unit 广泛引用，纯机械高风险），新命名一律用新规则。

**仓库边界 = 架构层边界，不按 crate 拆**：

- `rip-core` = L0–L3 全部 core crate + apps + web + workers(core) —— **本体**
- `rip-pack-security` = L4 的 5 个 domain crate + 6 个 domain 模块 —— 需要独立发版时再拆
- `rip-pack-development` = 未来开发域包

**明确当前不拆**：`arch_dep_check.py` 已证 core 对 domain 零反向依赖，拆库技术就绪，
但在没有独立发版节奏时拆只会增加 CI 与版本对齐成本。ADR 只锁定**命名与边界定义**。

**已执行的具体动作**：

1. `docs/adr/ADR-001-naming-and-modular-repos.md`（新建，三层命名 + 规则 + 代价）
2. `scripts/naming_check.py`（新建，7 条规则码，接入门禁 4）
3. `rip-semgrep-guard` → `rp-semgrep-guard`（唯一真实违规，含 manifest `binary_sha256` 重算）
4. GitHub 仓库改名 `research-intelligence-platform` → `rip-core`（旧名自动重定向）
5. 本地目录 `research-platform` → `rip-core`（含 21 个文件里的绝对路径 + 8 个 worktree 元数据修复）
6. Studio 项目 `name` / `services` 对齐

**改名踩过的坑**（下次改仓库目录必看）：

- worktree 元数据会失效：`.git/worktrees/*/gitdir` 与 `.agents/worktrees/*/.git` 里写的是
  绝对路径，改名后 `git worktree list` 全部 prunable。要批量改这 16 个文件。
- `git ls-tree` 比对型测试（`kernel_zero_touch`、`first_batch_b5` 的钉定摘要）会因为
  路径字符串变化而红，**必须先提交改动再重算基线**（基线读的是 HEAD）。
- `b2_protected_scripts_untouched_by_tests` 要求 `scripts/` 无未提交改动，
  **有 M 就红** —— 提交后再跑。

### 7.3 尚未做的（不在用户两条要求内，但值得知道）

- `RIP_DUAL_RUN` 双跑开关未实现（§5.6）
- `crates/domain-ports/` 契约 crate 未建（§5.6，效果已被 S2/S3 覆盖）
- `apps/server/selftest_rt4.sh` 断言过时（仍写「29 份派发面」，现 46），**不在 CI**，不阻断

---

## 8. 复跑工具清单（不读文档直接跑）

| 工具 | 命令 | 期望 |
|---|---|---|
| 四道门禁 | `python3 scripts/verify_gates.py` | `4×PASS` |
| 依赖方向 | `python3 scripts/arch_dep_check.py` | exit 0，`rule-violations=0` |
| 域耦合 | `python3 scripts/arch_domain_coupling_check.py` | **exit 0 / violations=0** |
| 命名规范 | `python3 scripts/naming_check.py` | exit 0 |
| 契约一致性 | `cargo run -p knowledge-contracts --bin check_contracts --offline` | `OK —— 10 个模块契约版本/方法/章节全部一致（契约面 1.0.0）` |
| F2 契约检查 | `python3 scripts/f2_contract_check.py` | exit 0 |
| F1 验收探针 | `python3 docs/architecture-3.0/audit-f1/verify/f1_acceptance_probe.py {a1..a6\|c-history}` | exit 0 |
| F3 验收探针 | `python3 docs/architecture-3.0/audit-f3/verify/f3_acceptance_probe.py all` | `35 passed 0 failed` |
| F4 验收探针 | `python3 docs/architecture-3.0/audit-f4/verify/f4_acceptance_probe.py` | 全绿 |
| F7 迁移回滚 | `bash scripts/f7_migration_rollback_verify.sh` | exit 0 |
| 全量回归 | `cargo test --offline --workspace --no-fail-fast` | 全绿（244 套件） |
| Python workers | `python3 -m unittest discover -s workers/python/tests -v` | 256 OK / skip 30 |
| Web | `cd web && npm run typecheck && npm run test` | typecheck OK / vitest 162 passed |

---

## 9. 建议接手顺序

**上一轮的 7 步已全部完成**（原文保留在这里是为了让接手人知道这条路走过了）：

```
1. 修 §4.1（rtk 下线收尾）        ✅ b5d33dfa
2. 修 §4.2（browser 测试）         ✅ 87138aa3
3. 提交未跟踪交付物 + .gitignore   ✅ 62e0e781
4. 全量验证四侧                    ✅ 全绿
5. git push origin main           ✅ 3835d484
6. 命名方案 A/B/C 并执行           ✅ ADR-001 + rip-core
7. item5（S1~S5）                 ✅ 9cc1a074 → b16653f5
```

**现在真正该做的，按价值排序**：

```
1. ✅【已完成 2026-12-05】用真实数据跑端到端
   ├─ rt poc export-index → 已导出 753 行（= poc 表 14864 行里 source<>'nuclei' 的部分）
   ├─ rp-search-index build → doc_count 163876，rtis_weapon_candidate 753
   └─ rp-search-index query "Kingdee,金蝶" → 命中 rtis:weapon-candidate:900008
   详细输出见 §12 的实测记录表。

2. ✅【已完成 2026-12-05】把 server 真起来，走一次 HTTP 检索
   `RP_PORT=7899 RP_AUTH_TOKEN=... python3 apps/server/rp_server.py` 起服务后
   `GET /api/curated-pocs/search?q=Kingdee&limit=3` → HTTP 200，`elapsed_ms 175.24`。
   文件时间戳证明 S2 两条新链路在服务里真跑过：
   - `rip-data/derived/rtis-neutral-index.json` 12:44:51 ← `_refresh_rtis_export()`
     内部 spawn `rt poc export-index`
   - `rip-data/derived/curated-poc-search.db` 12:45:24 ← `_ensure_curated_search_index()`
     内部 spawn `rp-search-index build`
   `total=0` 不是链路问题：`handle_curated_poc_search` 把 `--resource-type` 写死
   `rtis_poc`（`rp_server.py:1766`），而 overlay `entries=0` 故该面无文档；
   753 条在 `rtis_weapon_candidate` 面，用 CLI 同库可检索到
   （`query --resource-type rtis_weapon_candidate --keywords COS` → 命中
   `rtis:weapon-candidate:2`，见 §12）。
   **未验证项**：`/api/search`（PG 情报核通道）在本机未通过 —— PG 未启动，
   `rp-search-unified` 返回 `{"error":{"code":"pg_unavailable",...}}`，
   服务映射成 502 `unified_search_bad_output`（信息不足，错误分类可改进）。
   要在 PG 起来后复验这一条。

3. 【补】`RIP_DUAL_RUN` 双跑（若准备上生产）—— §5.6

4. 【清理】`apps/server/selftest_rt4.sh` 的过时断言（不在 CI，可选）

5. 【可选】真引入第二套 domain 实现时，再抽 `crates/domain-ports/` trait
   —— 现在抽是过度设计（只有一套实现）
```

**判断「还要不要做」的原则**：本仓库当前的绿是「测试与静态检查的绿」。
测试绿 ≠ 系统能跑。第 1、2 条已补上（真实数据通路 + 真实 HTTP 服务各验一次）。
仍未验证的只剩 PG 情报核通道（`/api/search`），前提是本机把 PG 起起来。

---

## 9.5 CI 状态（2026-12-05）

**GitHub Actions 全绿**：run `47479612681`（提交 `abd0bfdf`）→
8 个 job 全部 success —— SQLite performance smoke / 协议一致性载具（REST vs MCP）/
Browser visual and accessibility gate / Python worker 测试 / Web 工作台 /
PostgreSQL migrations and Phase 7 integration / Repository and dependency security gate /
Rust workspace（测试与 clippy 零警告）。

此前连续失败的两个 job 与对应修复：

| Job | 症状 | 根因 | 修复 |
|---|---|---|---|
| PostgreSQL migrations | `no test target named \`run_manifest\` in \`intel-db\`` | item1 把 `run_manifest.rs` 与 `report_generation_e2e.rs` 搬到 `knowledge-orchestrator`，`ci.yml:82,85` 仍写 `-p intel-db` | `443f62b5` 改 `-p knowledge-orchestrator`；顺带修 `scripts/rip_p1_acceptance.sh:70` 的 `parser_pipeline` |
| 协议一致性载具 | `rp-admin caller-add ... error: migrate /home/runner/work/**research-intelligence-platform**/.../migrations: No such file or directory` | 路径里是**旧仓库名**。`rp-admin` 的 `repo_root()` 用 `env!("CARGO_MANIFEST_DIR")`（编译期常量，把仓库路径烧进二进制）；CI cargo 缓存 key 只看 `Cargo.lock`，看不见仓库改名，于是复用指向旧绝对路径的旧产物 | `f391ea9b` 让路径运行时自愈（`RP_REPO_ROOT` → 编译期锚（若 `migrations/` 存在）→ 从 cwd/exe 上溯 8 层）+ `abd0bfdf` 缓存 key 加 `${{ github.event.repository.name }}` |

**这两条是本次改名的真实代价，不是偶发**：仓库改名会打断所有「编译期绝对路径 +
缓存」的组合。以后再改仓库名，记得同时看 CI 缓存 key。

---

## 10. 关键文件索引

| 想知道什么 | 看哪里 |
|---|---|
| 架构 3.0 全貌 | `docs/architecture-3.0/00-executive-summary.md` |
| 32 个 crate 的分层归属 | `docs/architecture-3.0/audit-f4/layers.json`（`layerNames` + `crates` + `sameLayerContract`） |
| 现存违规基线 | `docs/architecture-3.0/audit-f4/dependency-baseline.json`（现为 0 条） |
| L1 数据归属矩阵 | `docs/architecture-3.0/13-l1-data-ownership-matrix.md` |
| 十模块契约 | `crates/knowledge-contracts/contracts/*.md`（10 份）+ `src/*.rs` |
| 六项遗留裁决 | `docs/architecture-3.0/audit-f8/six-legacy-rulings.md` |
| V-01 拆分方案 | `docs/architecture-3.0/audit-f8/item1-v01-split-plan.md` |
| Security Pack 范围 | `docs/architecture-3.0/audit-f5/01-security-pack-scope.md` |
| 迁移五步 | `docs/architecture-3.0/audit-f5/02-migration-plan.md` |
| 双跑判据 | `docs/architecture-3.0/audit-f5/03-dual-run-consistency.md` |
| 适配层移除计划 | `docs/architecture-3.0/audit-f5/04-adapter-removal-plan.md` |
| 注册面模型 | `docs/architecture-3.0/audit-f3/proposal-A-registry-plane.md` |
| 历史阶段交接 | `docs/SESSION-HANDOFF.md`、`docs/HANDOVER-*.md` |

---

## 11. 数据/口径裁决（已定案，别重开）

| 主题 | 裁决 | 依据 |
|---|---|---|
| **SQLite/PG 双核** | **双核分别成立，不合并不降级**。SQLite `knowledge` 表（46 行）= 只读展示面 + ETL 残留（`etl_m6.py` 2026-11-05 一次性灌入，`source_system='rtis-knowledge'`）；PG `knowledge_cards` / `knowledge_card_vectors` / `knowledge_entity_refs` 才是活写入面 | 全仓 `INSERT INTO knowledge` 仅 3 处，全在 `curated_knowledge.rs:392/394/396` 的 `#[cfg(test)]` fixture |
| **R3（workflow 整数版本）** | **批准有损映射**：`registry_entry.version` 存 `"1.0.0"` 派生值（035 的 `CHECK (version GLOB '[0-9]*.[0-9]*.[0-9]*')` 只接受 semver），`ext.workflow_int_version` 存原整数。只作用注册面，不碰 workflow 原表 | `035_registry_entry.sql` 约束 |
| **R4（20 行脏数据）** | **批准 `reconcile` 默认只报 `source_system='tool-registry'` 的行**，脏行用 `--include-legacy` 开关。脏数据迁移是 F2 交付项，F3 不背锅 | `proposal-A-registry-plane.md:598-599` |
| **基线指标** | `tool_run` 7 行有耗时，`agent_run`/`workflow_run`/`artifact`/`wsw_*` 全 0 行，**不得为填 KPI 编数**。样本 <30 只出明细不出分位数 | F1 `05-baseline-metrics-plan.md` |
| **`/api/metrics`** | **永不入基线**（进程内 dict，重启清零） | 同上 |
| **存储层微基准** | 单次运行偏差可达 44%~45%，跨日期对比必须先做「`parameters` 写进报告」那 3 行 | F1 `a5 §3.4` |

---

## 12. 复现「已交付」状态的最小清单

接手时想确认「文档说的是真的」，按这个顺序跑，每步都有明确期望值。

```bash
cd /media/emo/code/pensting/rip-core
export CARGO_TARGET_DIR=/media/emo/code/pensting/rip-core/target

# 0. CI 状态（期望 success；gh 可用时）
gh run list --limit 1 --repo emoeem/rip-core --json conclusion -q '.[0].conclusion'

# 1. 推送状态（期望 0）
git fetch origin main -q && git rev-list --count origin/main..main

# 2. 四道门禁（期望 4×PASS）
python3 scripts/verify_gates.py

# 3. 域耦合归零（期望 violations=0）
python3 scripts/arch_domain_coupling_check.py

# 4. 命名合规（期望 exit 0）
python3 scripts/naming_check.py

# 5. 全量回归（期望 0 failed）
cargo test --offline --workspace --no-fail-fast 2>&1 | grep -c "test result: FAILED"

# 6. 真实数据通路（S2 的关键，单测覆盖不到）
./target/debug/rt poc export-index --out rip-data/derived/rtis-neutral-index.json
#   期望：打印 "已导出 N 行 -> ..."，N 应等于 knowledge.db 里 source<>'nuclei' 的 poc 行数

./target/debug/rp-search-index build \
  --platform-db migrations/platform.db --plugin-db migrations/dev-p6.db \
  --catalog-db migrations/sources-snapshot/catalog.db \
  --rtis-export rip-data/derived/rtis-neutral-index.json \
  --curation-overlay integrations/rtis/curation/k_meta_overlay.json \
  --index-db rip-data/e2e/search.db --rebuild
#   期望：doc_count > 16 万，rtis_weapon_candidate ≈ 上一步的 N
```

**两条判据为什么重要**：

- 第 3 条（域耦合）是本轮 item5 的**唯一验收判据**。它归零不代表代码好看，代表
  「内核不再依赖任何 domain 侧的协议、表结构、文件布局、安装位置」。
- 第 6 条是 S2 的**真实成败**。单测用的是构造的导出文件（3~7 行），真实导出是
  753 行、17 个字段、跨 SQLite 两张表（`poc` + 可选 `k_meta`），只有真数据能验证
  字段白名单和 nuclei 排除是否生效。

**2026-12-05 实测记录（这三步真的跑过，不是"应该能跑"）**：

| 步骤 | 实测输出 |
|---|---|
| `rt poc export-index` | `已导出 753 行 -> rip-data/derived/rtis-neutral-index.json` |
| 交叉核对 SQL | `poc` 表 14864 行；`source<>'nuclei'` **753 行** —— 与导出完全相等，nuclei 排除生效 |
| `rp-search-index build` | `doc_count: 163876` / `fts_rows: 163876` / `schema_version: 8` / `elapsed_ms: 31757` |
| 索引分布（`search_index_doc`） | catalog_entry 148500 / nuclei_template 14111 / **rtis_weapon_candidate 753** / document_markdown 284 / skill 125 / github_repo 79 / security_tool 22 / github_page 2 |
| `rp-search-index query` | `--keywords "Kingdee,金蝶" --resource-type rtis_weapon_candidate` → 1 命中 `rtis:weapon-candidate:900008`（K3Cloud 金蝶） |
| `rp-search-index query`（另一条） | `--keywords "COS" --resource-type rtis_weapon_candidate --include-candidates` → 5 命中，首条 `rtis:weapon-candidate:2`「腾讯云 COS 桶『万能重定向器』判定」 |

**真实 HTTP 服务链路（2026-12-05 另验，补 §9 第 2 条）**：

| 步骤 | 实测输出 |
|---|---|
| 起服务 | `RP_PORT=7899 RP_AUTH_TOKEN=... python3 apps/server/rp_server.py` → `listening http://127.0.0.1:7899 (db: migrations/platform.db, mode=ro)` |
| `GET /api/curated-pocs/search?q=Kingdee&limit=3` | HTTP **200**，`elapsed_ms: 175.24`，`search_status: no_match`，`total: 0` |
| `rtis-neutral-index.json` mtime | **12:44:51**（服务进程内 `_refresh_rtis_export()` spawn 出来的） |
| `curated-poc-search.db` mtime | **12:45:24**（服务进程内 `_ensure_curated_search_index()` spawn 出来的） |
| 索引分布回读 | 与上表完全一致（catalog 148500 / nuclei 14111 / **weapon_candidate 753** / …） |

**为什么 `total=0` 不是失败**：`handle_curated_poc_search` 把 `--resource-type` 写死成
`rtis_poc`（`apps/server/rp_server.py:1766`），而 overlay `k_meta_overlay.json` 当前
`entries=0`，所以 `rtis_poc` 面确实没有文档。753 条在 `rtis_weapon_candidate` 面。
**这是产品面的待办，不是链路缺陷**：若要让 Web 工作台搜到候选武器，需要给该接口
开口子传 `resource_type`，或让 overlay 审核出真实 `entries`。

**`/api/search`（PG 情报核通道）本机未通过**：PG 未启动时 `rp-search-unified` 返回
`{"error":{"code":"pg_unavailable","message":"Pool(Error(Some(\"error connecting to server\")))"}}`，
服务把它映射成 502 `unified_search_bad_output`（说的是「返回非 JSON」，实际是子进程
stdout 有合法 JSON 但 rc=1，错误分类不准确 —— 这是可改进点，不是链路断）。

**注意 `doc_count` 的构成**：`nuclei_template` 14111 条仍然进索引 —— 这是**另一条通路**
（platform.db 的模板表），不是 S2 改的那条。S2 只负责 `rtis_weapon_candidate` 这 753 条。
看分布时别把 14111 当成"nuclei 没被排除"的证据：排除的是 **RTIS `poc` 表里
source='nuclei' 的行**（14864-753=14111 行被排除掉了），平台的 nuclei 模板是独立数据源。

**`rip-data/e2e/` 要先建目录**：`rp-search-index` 不会替父目录 `mkdir -p`，
直接指一个不存在的目录会报 `unable to open database file`。这是 CLI 的既有行为，
不是 S2 引入的。

---

## 13. 实测更正区（接手人补充）

> 你跑出来与本文不符的，写在这里，注明日期与命令输出。

| 日期 | 项 | 本文写的 | 实测 | 命令 |
|---|---|---|---|---|
| | | | | |
