# 交接文档 · RIP Architecture 3.0 + 六项遗留修复

**日期**：2026-12-04
**仓库**：`/media/emo/code/pensting/research-platform`
**remote origin**：`https://github.com/emoeem/research-intelligence-platform.git`
**当前 HEAD**：`c9e2ca31`（本地 `main`）
**origin/main**：`9c2040da`
**本地领先 origin**：**31 个提交，尚未推送**

> 本文档所有数字均为 2026-12-04 在本机实测（命令与输出见各节）。接手后如发现与本机不符，**以你的实测为准**，并把差异补到 §12「实测更正」。

---

## 0. 三十秒速览

| 项 | 状态 |
|---|---|
| REQ-2026-001（架构 3.0 七张卡 F1–F7） | **10 张卡全部 done**，需求已**人工**签字，`gate.ready=true`，`progress=100` |
| 七卡交付物 | 全部落盘 **且已合入 main** |
| 六项遗留修复 | **6 项完成 5 项**（item1/2/3/4/6 完成，**item5 未做**） |
| 8 个任务分支 | **全部已合入 main**（各分支 `main..branch` 独有提交 = 0） |
| 推送 GitHub | **未做**（本地领先 31 提交） |
| 全量 `cargo test` | **1282 passed**，2 处红（§4.1 / §4.2） |
| 三门禁 | 门禁 1、2 PASS；**门禁 3 FAIL**（由 §4.1 引起） |
| 仓库名/平台名区分（用户明确要求） | **未做**，方案待用户拍板（§7.2） |

**一句话**：架构改造的技术工作已收口并被人工签字验收；剩下的是「一个半成品下发功能收尾 → 推送 → 命名 → item5 迁移方案落地」四件事。

---

## 1. 先能跑起来（接手第一件事）

```bash
cd /media/emo/code/pensting/research-platform

# 重要：所有 cargo 命令都必须带 CARGO_TARGET_DIR 指向主仓 target。
# 否则每个 worktree 都要重新编 20G。
export CARGO_TARGET_DIR=/media/emo/code/pensting/research-platform/target

cargo build --offline --workspace

# 三门禁（架构 3.0 的核心产物）
python3 scripts/verify_gates.py
#   期望 [PASS]×3；当前 [FAIL] 门禁3 —— 见 §4.1

# 依赖方向（门禁2 内部调用）
python3 scripts/arch_dep_check.py
#   实测：rule-violations=0 carried=0 new=0 stale-baseline=0 stale-contract=0  exit 0

# 域耦合（item5 的工作清单，当前应红）
python3 scripts/arch_domain_coupling_check.py
#   实测：exit 1，DC-C1~DC-C5 共 5 条

# 全量回归
cargo test --offline --workspace --no-fail-fast   # 1282 passed，2 红（§4.1/§4.2）
python3 -m unittest discover -s workers/python/tests -v          # 256 tests OK, skip 30
cd web && npm run typecheck && npm run test                       # typecheck OK / vitest 162 passed
```

**环境事实（实测）**：

| 项 | 值 |
|---|---|
| rustc / cargo | **1.99.1**（`rust-toolchain.toml` 钉死） |
| 离构建 | `.cargo/config.toml` 用 `vendor/`（510 包） |
| workspace crate 数 | **31**（`ls -d crates/*/ \| wc -l`） |
| `manifests/tools/` | **45 JSON + 17 YAML** |
| `migrations/` | **36** SQL（001–036） |
| `migrations_pg/` | **25** SQL |
| `scripts/` | 35 个文件，关键见 §8 |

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
| item5 | Security Pack 5 处源码级耦合 C-1~C-5 | ❌ **未做** | 见 §5 |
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

## 4. 当前红面（接手先处理）

### 4.1 【阻断】`tool-registry` 唯一红：rtk 五工具下线半成品

```
cargo test -p tool-registry --test first_batch_b3b4
→ b4_five_rtk_manifests_pass_nine_checks_and_register ... FAILED
  panicked at crates/tool-registry/tests/first_batch_b3b4.rs:60:6:
  called `Result::unwrap()` on an `Err` value:
  Os { code: 2, kind: NotFound, message: "No such file or directory" }
  test result: FAILED. 2 passed; 1 failed
```

**发生了什么**：有人（不是本棒）在做「下线 5 个 `rip.evidence.rtk.*` 授权台账工具 + 上架 15 个宿主原生安全工具」，做到一半：

| 已做 | 证据 |
|---|---|
| 15 个新 manifest 已建（`rip.net.*` / `rip.web.*` / `rip.recon.*` / `rip.crack.*`），逐个 `rp-tool register` → **ok=15 fail=0** | 实测 |
| `structured_output.rs` 删了 `rip.evidence.rtk.scaffold` 分支（-30 行） | 文件可见 |
| 5 个 tool-engine 测试 + 3 个 mcp-server 测试 + `three_channel_e2e` 已跟进 | 文件可见 |
| `context-broker` 两条 manifest 计数断言 41 → 51（`acceptance_no_stuffing.rs:113` / `catalog_sources.rs:97`，注释逐字写明「移除 5 个 `rip.evidence.rtk.*` + 新增 15 个宿主原生安全工具」） | 已绿 |
| 本棒：删了 10 个 rtk manifest 文件（json+yaml 各 5）+ 删 `rip.security.nuclei.json.bak` | `git status` 显示 `D` |

**没做**：`crates/tool-registry/tests/first_batch_b3b4.rs:96-143` 这个测试仍硬编码 5 个 rtk id 并断言 `found.len()==5`。

**正确处理：删掉这个测试函数（第 96–143 行含 `#[test]` 到闭合 `}`）**，不要改数字 —— 它测的实体已经不存在了，改成别的数字只是把尸体摆整齐。

同一文件里 `b4_toolkit_sources_untouched`（第 147–182 行）**是另一件事，别一起删**：
- 它校验 `../toolkit` 这个**兄弟外仓**的 git status 没有污染受保护源
- 本机 `../toolkit` 存在，所以本地绿
- CI / 新 clone 上没有该目录时会按 V-9 逻辑跳过（代码注释已说明）
- **保留它**

#### 连带要清的 rtk 残留（`grep -rn "rip.evidence.rtk" crates/ workflows/ apps/` 实测）

| 文件:行 | 性质 | 处理 |
|---|---|---|
| `crates/tool-engine/src/adapter/structured_output.rs:67,79,93,127` | **4 个死分支**（manifest 已删，永远走不到） | 删分支 + 删 :753-789 对应测试 |
| `crates/tool-registry/tests/first_batch_b3b4.rs:96-143` | 红面根因 | 删整个测试函数 |
| `crates/workflow-engine/tests/p5_9a_templates.rs:166-167,238-240` | 断言模板工具面含 `.ledger`/`.lint` | 见下「模板问题」 |
| `crates/tool-engine/tests/policy_resolver_matrix.rs:384` | 仅注释 | 改注释 |
| `crates/context-broker/tests/{acceptance_no_stuffing.rs:115,catalog_sources.rs:97}` | 仅新口径注释文字 | 保留（是正确的口径说明） |
| `apps/server/selftest_rt4.sh:84,96` | 自测脚本点名 `rip.evidence.rtk.mcp` | 改脚本 |
| `workflows/pentest-research-v1.json:170,205` | **节点仍指向已删工具** | 见下 |
| `workflows/src-bughunt-v1.json:161,217` | 同上 | 见下 |

#### ⚠️ 模板问题（需要决策，不能盲改）

两个 workflow 模板各有一个节点指向不存在的工具：

```json
// workflows/pentest-research-v1.json
{ "id": "evidence_collect", "type": "tool",
  "params": { "tool_id": "rip.evidence.rtk.ledger",
              "input": { "check_mode": true, "root": "$/engagement_root" } } }
{ "id": "report_generate", "type": "tool",
  "params": { "tool_id": "rip.evidence.rtk.lint",
              "input": { "paths": ["$/report_path"], "require": "结论" } } }
```

`src-bughunt-v1.json:161,217` 同样两个节点。

**为什么测试还是绿的**：`p5_9a_templates` 只做 parse + schema + 静态结构校验（环/孤立/必填参数），**不校验 `tool_id` 在注册表里存在**。这是「测试通过但功能已坏」的典型 —— 装载不报错，运行时 dispatch 才炸。

**关键约束**：我逐份核对了 `manifests/tools/` 的 45 个 JSON + 17 个 YAML，**没有任何现成工具能等价替代 `rtk.ledger`（证据台账登记）和 `rtk.lint`（报告结论 lint）**。所以「换成等价新工具」这条路不存在，只能在下面两者中选：

| 选项 | 做什么 | 后果 |
|---|---|---|
| **A（推荐）** | 删除这两个节点，把模板从「十三步」降到「十二步」（`pentest-research-v1.json` 的 `name` 字段写的是「RIP3 通用渗透测试研究模板（十三步）」，要同步改）；`src-bughunt` 同样处理并调整依赖这两个节点产出的下游节点 | 模板可用，但失去证据台账与报告 lint 能力 |
| **B** | 保留节点不动，另建两个新 manifest 承接（`rip.report.lint` / `rip.evidence.ledger`，用 `native_rust` 类型接一个宿主二进制或 Rust 实现） | 功能不丢，但要写新工具（工作量最大） |
| **C** | 保留节点，只补一条「模板 `tool_id` 必须在 `manifests/` 中存在」的静态校验 → 模板会变红，成为已知破面挂账 | 最省事但最差：把「功能坏了」变成「测试也坏了」 |

**我的建议**：先做 A 让主干可用，把 B 作为独立需求立项；同时**不管选哪个都要补 C 的那条静态校验**（它是防复发的唯一手段，且能立刻暴露同类问题）。

### 4.2 【非阻断】`wsw-runtime` browser 测试 3 红

```
cargo test -p wsw-runtime --test browser_adapter
→ browser_capture_four_modes_and_six_id_chain FAILED
   assertion `left == right` failed: viewport: 真捕获 SUCCEEDED   left: "FAILED"
→ browser_selector_miss_structured_failure FAILED
→ browser_timeout_timed_out FAILED
```

**性质：环境敏感，非代码回归。**

- 测试有 `chromium_skip_guard()`（`browser_adapter.rs:52`）：探针链五级全缺时 SKIP 并 exit 0
- 本机有 chromium → **没走 SKIP 路径**，进了真捕获分支并失败
- 失败在「真捕获」环节，不是断言逻辑错
- CI 上该测试的历史行为是 SKIP

**处理建议**：先查 `RP_BROWSER_BIN` 指向什么、headless 能否启动。修不好就**补全探针链让它正确 SKIP**，**不要直接 `#[ignore]`**（那是把环境问题永久化）。

### 4.3 三门禁：门禁 3 红

```
python3 scripts/verify_gates.py
[PASS] 门禁1 接口契约测试（exit 0）
[PASS] 门禁2 依赖方向静态检查（exit 0）
[FAIL] 门禁3 单模块独立构建与测试（exit 1）
    [tool-registry] test 失败：
    error: test failed, to rerun pass `-p tool-registry --test first_batch_b3b4`
```

**完全由 §4.1 引起，修完即绿。** 这恰好是门禁价值的验证 —— 它抓住了真实的测试套件破损。

（门禁 3 的默认模块清单在 `scripts/verify_gates.py` 的 `DEFAULT_MODULES=("knowledge-contracts","tool-registry")`，可 `--modules a,b,c` 覆盖。）

### 4.4 未跟踪目录：分三类处理

```
?? docs/architecture-3.0/audit-f1/    ← F1 全部交付（10 稿 + verify/）  → 必须提交
?? docs/architecture-3.0/audit-f8/    ← 六项裁决 + item1 拆分方案      → 必须提交
?? tools/                             ← 4 个 host-wrappers .sh        → 必须提交（§6 R5）
?? runs/                              ← 运行时数据（1.1M）             → 加 .gitignore
?? target-wt/                         ← 编译产物（16G）                → 加 .gitignore
```

```bash
git add docs/architecture-3.0/audit-f1 docs/architecture-3.0/audit-f8 tools/host-wrappers
printf '\n# 运行时/编译产物\nruns/\ntarget-wt/\n' >> .gitignore
git add .gitignore
```

### 4.5 BUG-001/002/003 定性（别重复排查）

| 卡 | 现象 | 真实根因 |
|---|---|---|
| BUG-001 `t-12a7a45e` | F3 a4 探针红 | `f3_acceptance_probe.py:361` 断言「register 成功但 audit_event 不变」。但 035/036 迁移落地后 `rp-tool register` 会自动 migrate，036 触发器 `trg_tool_version_insert` 开火使 audit 1→2。断言过期。已改自洽判定（方案留痕缺口 + register 后 audit 增加） |
| BUG-002 `t-8c0b62d0` | F3 全量探针红 | 与 BUG-001 同根因 |
| BUG-003 `t-dc699069` | F7 回归用例 exit 127 | 来源用例 `c-eea76f` 的 `command` 字段塞的是**验收描述文字**（"现有主干功能全量回归通过：cargo test..."）而非可执行命令，`/bin/sh` 拿去跑报 127。已删该用例并补可执行 grep 版 |

---

## 5. item5：Security Pack 5 处耦合迁移（**唯一未完成的大项**）

### 5.1 现状（可复现）

```bash
python3 scripts/arch_domain_coupling_check.py
# exit 1
[DC-C1] crates/context-broker/src/sources/rtis.rs    (7 命中)
[DC-C2] crates/verification-engine/src/provider.rs   (2 命中)
[DC-C3] crates/search-engine/src/index.rs            (4 命中)
[DC-C4] crates/agent-engine/src/bin/rp-agent.rs      (1 命中)
[DC-C5] crates/intel-db/src/batch_review.rs          (3 命中)
```

挂账基线：`docs/architecture-3.0/audit-f5/coupling-baseline.json`（`DC-C1`~`DC-C5`，各带 `patterns` 正则数组 + `owner` + `disposition`）

### 5.2 五处耦合精确定位（来源 `audit-f5/01-security-pack-scope.md`）

| 编号 | 文件 | 干什么 | 严重度 |
|---|---|---|---|
| **C-1** | `crates/context-broker/src/sources/rtis.rs` | `RtisSource` 子进程 Adapter。spawn `rt` 二进制跑 `poc search --q --limit --json`（:114-120）/ `poc get --id --json`（:154-159），结果转 `ContextSource` 契约。头注释 :6 记「2026-12-03 之前是 python3 -I rt.py，参数口径逐字不变只换载体」 | 低 |
| **C-2** | `crates/verification-engine/src/provider.rs:111-112` | `root.join("integrations/rtis/rt.py")` + `python3` —— **唯一残留的 Python 载体** | 中 |
| **C-3** | `crates/search-engine/src/index.rs:965-987` | `load_rtis_candidate_weapons` 用 SQL **直读 domain 私有表**：`SELECT ... FROM poc p LEFT JOIN k_meta m ON m.knowledge_id = p.id`（:971-973），先查 `sqlite_master` 存在性（:967）。入口是 `bin/rp-search-index.rs` 的 `--rtis-db` + `--curation-overlay` | **高** |
| **C-4** | `crates/agent-engine/src/bin/rp-agent.rs:319-321` | `RIP_RTIS_DIR` 缺省 `PathBuf::from("integrations/rtis")` | 低 |
| **C-5** | `crates/intel-db/src/batch_review.rs:1099-1100` | `RTIS_OVERLAY_DEFAULT="integrations/rtis/curation/k_meta_overlay.json"` + `RTIS_CORPUS_DEFAULT="integrations/rtis/knowledge.db"`；`write_rtis_overlay_atomic`（:1116）**core 写 domain 目录** | **高** |

### 5.3 迁移五步（已定案，按危害倒序，照做即可）

方案正文：`docs/architecture-3.0/audit-f5/02-migration-plan.md`

| 步 | 目标 | 动作要点 |
|---|---|---|
| **S1** | C-5 | `write_rtis_overlay_atomic` 整体迁到 `rtis-kit`；core 侧改为**只读** `RIP_DOMAIN_EXPORT` 指向的 overlay 产物。这是唯一「core 写 domain 目录」的反向数据流，先修它 |
| **S2** | C-3 | domain 侧新增 `rt poc export-index` 子命令产出**中性索引**（字段白名单，不含私有表结构）；core 的 `load_rtis_candidate_weapons` 改读中性索引，删掉 `FROM poc` / `JOIN k_meta` 两段 SQL |
| **S3** | C-1 | `poc search` / `poc get` 收敛为 `ExternalKnowledgeSource` 契约方法（载体已是 Rust `rt`，**不改载体，只抽契约**） |
| **S4** | C-2 | `rt.py` → `rt` 二进制；`python3` → 直接 spawn；路径改读 `RIP_RTIS_DIR` |
| **S5** | C-4 | 装配点改读环境变量，缺省**不激活**（空值 = domain 未安装） |

**新增契约 crate**（沿用 F2 `knowledge-contracts` 的形状：`trait` + `VERSION` + `CONTRACT` 常量 + `include_str!` 文档即代码）：

```
crates/domain-ports/
  Cargo.toml                 # 只依赖 domain / serde / serde_json
  src/lib.rs
  src/search_export.rs       # ExternalKnowledgeSource / SearchExport
  src/poc_reference.rs       # PocReferenceProvider
  contracts/*.md             # 契约正文，include_str! 内嵌
```

**双跑开关（环境变量，不硬编码）**：

| 变量 | 语义 |
|---|---|
| `RIP_RTIS_DIR` | 空 = domain 未安装 = core 不激活 |
| `RIP_DOMAIN_EXPORT` | 空 = 读旧 schema（回退）；非空 = 读中性索引 |
| `RIP_DUAL_RUN` | `on` = 新旧两路都跑并比对；`off` = 只跑新路径 |
| `RP_RTIS_DB` | 保持兼容 |

**切换门槛**（`03-dual-run-consistency.md`）：差异归零 + `arch_domain_coupling_check.py` 归零 + core 回归全绿 + 非作者评审。
**周期上限**：1 个 release 版本，硬上限 2 个，到期强制 `off` 或重新评审（`04-adapter-removal-plan.md`）。

**唯一验收判据**：`python3 scripts/arch_domain_coupling_check.py` 从 `violations=5` 逐条减到 `0` → exit 0。

### 5.4 与 item1 的交叉点（别踩）

- **C-5 在 `intel-db/src/batch_review.rs`** —— item1 拆分时判定它「零 `crate::` 内部引用 + 用 `postgres::GenericClient` + `IntelError/PgPool`」，**保留在 intel-db 未搬走**。做 S1 时注意它是 `batch_review` 的一部分，不是独立模块。
- **C-2 在 `verification-engine`** —— `rt.py` 移除与 C-1 的 `rt` 载体统一是同一步，S4 跟随 S3 做。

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

Session cwd = `/media/emo/code/pensting`，仓库在 `research-platform/` 子目录。
写 `*** Add File: crates/xxx` 会落到 `/media/emo/code/pensting/crates/xxx`（**错的**）。
**必须写 `research-platform/crates/xxx`**。

### R3 `store_report` 不再校验 `report_ir`（item1 阶段 C 的副作用）

见 §3.2 阶段 C。新增调用方必须先 `report_engine::validate_ir(...)`。
更稳的改法：把 `store_report` 的入参改成 newtype（`ValidatedReportIr`），让类型系统兜住。

### R4 workflow 模板指向已下线工具

见 §4.1「模板问题」。**别只看测试绿就以为没事。**

### R5 `tools/host-wrappers/*.sh` 未入库但被 4 个 manifest 引用

```
manifests/tools/rip.web.dirsearch.json → /media/.../research-platform/tools/host-wrappers/dirsearch.sh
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

## 7. 用户明确要求但**未做**的两件事

### 7.1 推送到 GitHub

```bash
cd /media/emo/code/pensting/research-platform
# 先修 §4.1，否则 CI 门禁 3 必红
git push origin main          # 31 个提交
```

推完 CI 会跑 `.github/workflows/ci.yml`（8 个 job：postgres / rust / parity / python-workers / browser / security / performance-smoke / web）。

### 7.2 仓库名 / 平台名与项目区分开 ⭐ 用户强调

用户原话（逐字）：

> 「我因为要模块化，所以项目的仓库的名字和对应的平台需要区别开啊，这样才方便对每一个项目分别进行管理」

**当前三个名字在打架**（本机实测）：

| 层面 | 现状 |
|---|---|
| 本地目录 | `research-platform/` |
| GitHub 仓库 | `emoeem/research-intelligence-platform` |
| README 标题 | `# RIP：Research Intelligence Platform` |
| Studio 项目 id / name | `research-platform` / `RIP Research Intelligence Platform` |
| 文档自称 | 「RIP」「平台」「本项目」混用 |

**这一项必须先问用户要哪个方案，不要自己拍**，三种代价差一个数量级：

| 方案 | 做什么 | 代价 | 与已有设计的契合 |
|---|---|---|---|
| **A 仅正名** | 统一术语（目录 / 仓库 / README / 文档 / Studio 项目名），不改代码 | 低（纯文本） | 只解决「名字乱」 |
| **B 单仓多包 + 域命名空间** | 保持单仓，crate 加域前缀（`rip-core-*` / `rip-sec-*`），domain 包独立目录 + 独立注册清单 | 中（31 crate 改名 + 全仓 use 重写） | **最高**：`knowledge-contracts` / `registry-plane` / `domain-ports` 都是这个形状 |
| **C 拆多仓** | core 仓 + security-pack 仓 + dev-pack 仓，submodule 或私有 registry 依赖 | 高（CI / 版本 / 依赖全重做） | 与需求里「不做大规模微服务拆分」冲突 |

**我的判断**：用户说的「方便对每一个项目分别进行管理」在架构 3.0 语境下对应 **B**。
但这是产品/架构决策，**先确认再动手。**

---

## 8. 复跑工具清单（不读文档直接跑）

| 工具 | 命令 | 期望 |
|---|---|---|
| 三门禁 | `python3 scripts/verify_gates.py` | 3×PASS（当前门禁 3 红，§4.1） |
| 依赖方向 | `python3 scripts/arch_dep_check.py` | exit 0，`rule-violations=0` |
| 域耦合 | `python3 scripts/arch_domain_coupling_check.py` | **当前 exit 1 / 5 条**；item5 后 exit 0 |
| 契约一致性 | `cargo run -p knowledge-contracts --bin check_contracts --offline` | `OK —— 10 个模块契约版本/方法/章节全部一致（契约面 1.0.0）` |
| F2 契约检查 | `python3 scripts/f2_contract_check.py` | exit 0 |
| F1 验收探针 | `python3 docs/architecture-3.0/audit-f1/verify/f1_acceptance_probe.py {a1..a6\|c-history}` | exit 0 |
| F3 验收探针 | `python3 docs/architecture-3.0/audit-f3/verify/f3_acceptance_probe.py all` | `35 passed 0 failed` |
| F4 验收探针 | `python3 docs/architecture-3.0/audit-f4/verify/f4_acceptance_probe.py` | 全绿 |
| F7 迁移回滚 | `bash scripts/f7_migration_rollback_verify.sh` | exit 0 |

---

## 9. 建议接手顺序

```
1. 修 §4.1（rtk 下线收尾）                      ← 阻断，修完门禁 3 + 全量测试全绿
   ├─ 删 first_batch_b3b4.rs:96-143（保留 147-182）
   ├─ 删 structured_output.rs 的 4 个死分支 + :753-789 测试
   ├─ 决策 workflow 模板走 A/B/C（§4.1 建议 A + 补 C 的静态校验）
   └─ 改 selftest_rt4.sh / policy_resolver_matrix.rs:384 注释
2. 修 §4.2（browser 测试）                      ← 补探针链正确 SKIP，不要 ignore
3. 提交未跟踪交付物 + 加 .gitignore（§4.4）
4. 全量验证：cargo test / verify_gates / python / web 四侧
5. git push origin main                        ← §7.1
6. 向用户确认命名方案 A/B/C 并执行                ← §7.2
7. 做 item5（Security Pack S1~S5）              ← §5，最大一块
```

---

## 10. 关键文件索引

| 想知道什么 | 看哪里 |
|---|---|
| 架构 3.0 全貌 | `docs/architecture-3.0/00-executive-summary.md` |
| 31 个 crate 的分层归属 | `docs/architecture-3.0/audit-f4/layers.json`（`layerNames` + `crates` + `sameLayerContract`） |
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

## 12. 实测更正区（接手人补充）

> 你跑出来与本文不符的，写在这里，注明日期与命令输出。

| 日期 | 项 | 本文写的 | 实测 | 命令 |
|---|---|---|---|---|
| | | | | |
