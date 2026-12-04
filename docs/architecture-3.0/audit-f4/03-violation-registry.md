# 03 · 现存违规登记与处置

对应验收：**a3**「现存违规点全部登记在案，逐项标注『本期修复』或『挂账+期限』；挂账项数量作为基线，不得新增（新增即检查失败）」

判定用 F1 `04-dependency-graph.md` §4.0 三条判据，**三条同时成立**才算分层违规：
①方向逆序 ②同质职责 ③可消除。下表逐条标注三条件是否成立。

---

## 1. 总表

| # | 违规边 | 层位 | ① | ② | ③ | 处置 | 期限 |
|---|---|---|---|---|---|---|---|
| G-01 | `resource-engine -> tool-registry` | L1→L2 | ✅ | ✅ | ✅ | **本期修复（已收口）** | 已修复，见下方 `4568eb54` |
| G-02 | `intel-db -> verification-engine` | L1→L2 | ✅ | ✅ | ✅ | 挂账 | V-01 拆分批次 B1 |
| G-03 | `intel-db -> research-engine` | L1→L2 | ✅ | ✅ | ✅ | 挂账 | V-01 拆分批次 B2 |
| G-04 | `intel-db -> report-engine` | L1→L2 | ✅ | ✅ | ✅ | 挂账 | V-01 拆分批次 B2 |
| G-05 | `intel-db -> document-router` | L1→L2 | ✅ | ✅ | ✅ | 挂账 | V-01 拆分批次 A |
| G-06 | `intel-db -> tool-engine` | L1→L2 | ✅ | ✅ | ✅ | 挂账 | V-01 拆分批次 A |
| G-07 | `intel-db -> tool-registry` | L1→L2 | ✅ | ✅ | ✅ | 挂账 | V-01 拆分批次 A |
| G-08 | `intel-db -> runtime-gateway` | L1→L2 | ✅ | ✅ | ✅ | 挂账 | V-01 拆分批次 A |

**基线现在 = 7 条**（全部是挂账）。原始登记是 8 条，G-01 作为本期修复项在提交 `4568eb54`
里修掉，随后按四步收口（`--update-baseline`）把基线从 8 降到 7——`R-BASELINE-STALE`
强制要求这么做，修了不删会让基线退化成永久豁免。
**挂账 = 7 条**，全部绑在 V-01 拆分批次上，不允许无期限挂账。

> 基线是「当前现存违规数」的快照，不是历史常量。再消化掉一条挂账，基线就该是 6，
> 检查器和验收探针都不需要改（判据是自洽：`rule-violations == baseline == carried`
> 且 `new/stale` 全 0），只有本表和 `README §4` / `02 §6` 的数字要跟着改。

> F1 的 V-01 只数了 7 条（`intel-db` 的 7 个上层引擎）。**G-01 是 F1 漏掉的第 8 条**——
> `resource-engine` 标 L1、`tool-registry` 标 L2，F1 的违规表没有覆盖它（04 §6 未列）。
> 本卡把它补进登记，这是 a3「全部登记在案」的实际增量。

---

## 2. 逐条登记

### G-01 · `resource-engine -> tool-registry`（本期修复）

**状态**：**已修复并收口**，提交 `4568eb54`（4 文件 +14/−14），基线已由 8 条降为 7 条。
下方保留修复前的原始登记（a3 要求「现存违规点全部登记在案」，登记内容含修法依据，
删掉会让后来人看不出这条为什么曾经违规范）。

**声明位置（修复前）**：`crates/resource-engine/Cargo.toml:16-17`
```toml
# SK-1 引用证据固化（P6-9 第 7 步）用 sha256_hex：tool_registry::hash 复用
# （context-broker cache/assemble 同款先例，workspace 单一哈希口径）。
tool-registry = { workspace = true }
```

**使用点（修复前）**：全 crate 仅 1 处 — `crates/resource-engine/src/sqlite.rs:376-378`
```rust
/// sha256 hex（tool-registry::hash 复用，与 workspace 哈希口径一致）。
fn sha256_hex(data: &[u8]) -> String {
    tool_registry::hash::sha256_hex(data)
}
```
调用方是同文件 `:163` / `:166` / `:247`（excerpt 内容哈希校验）。

**三判据**：① L1 依赖 L2，成立。② 仓储层为算一个 SHA-256 去依赖整个工具注册表，成立。
③ 存在不引入新跨层边的重构（直用 `sha2`，L0 `database` 已这么做），成立。

**修法（方案稿）**（1 个 manifest 改 2 行 + 1 个函数改 5 行）：
```toml
# crates/resource-engine/Cargo.toml
-serde_json = { workspace = true }
-# SK-1 引用证据固化（P6-9 第 7 步）用 sha256_hex：tool_registry::hash 复用
-# （context-broker cache/assemble 同款先例，workspace 单一哈希口径）。
-tool-registry = { workspace = true }
+serde_json = { workspace = true }
+sha2 = "0.10"
```
```rust
// crates/resource-engine/src/sqlite.rs:375-378
-/// sha256 hex（tool-registry::hash 复用，与 workspace 哈希口径一致）。
+/// sha256 hex（与 workspace 哈希口径一致：小写 hex，无前缀）。
 fn sha256_hex(data: &[u8]) -> String {
-    tool_registry::hash::sha256_hex(data)
+    use sha2::{Digest, Sha256};
+    let mut hasher = Sha256::new();
+    hasher.update(data);
+    format!("{:x}", hasher.finalize())
 }
```

**实际落地（`4568eb54`，与方案稿有两处偏差，均可接受）**：
- manifest：`sha2 = { workspace = true }` 而非 `sha2 = "0.10"`——沿用 workspace 已钉定的
  `sha2 = "=0.10.9"`（根 `Cargo.toml:107`），比方案稿更严，**采纳**。
- 函数体：`Sha256::digest(data)` + `for byte in digest { out.push_str(&format!("{byte:02x}")) }`，
  与 `crates/tool-registry/src/hash.rs:13` 的参考实现**逐字节等价**（同为 SHA-256 小写 hex
  64 字符），只是把 `format!("{:x}", …)` 换成显式 `{byte:02x}` 循环。两种写法在
  `intel-db/src/object_store.rs:35`（`{:x}`）与 `wsw-message/src/cas.rs:94`（`hex_lower`）
  里也都存在，口径未分叉。

**收口证据（架构师独立复跑，非研发自述）**：
```
cargo test -p resource-engine --offline                      → 11 passed; 0 failed
cargo test -p plugin-runtime --offline --test sk1_extended_ingest → 4 passed; 0 failed
  （sk1_extended_ingest.rs:501-503 断言 v.excerpt_ok —— sha256_hex 的唯一外部行为覆盖）
cargo clippy -p resource-engine --offline --all-targets -- -D warnings → exit 0
python3 scripts/arch_dep_check.py  → crate-edges=112 judged=115 baseline=7 exit 0
python3 scripts/arch_dep_check.py --update-baseline → 基线 8→7，挂账项人工字段原样保留
```

**为什么不选「把 `sha256_hex` 下沉到 L0 `domain`」**：全仓 60+ 处
`tool_registry::hash::sha256_hex`，分布在 `agent-engine`(6 文件) / `context-broker`(assemble.rs:432,837、
cache.rs:247 + 2 测试) / `document-router`(router.rs:29 + 3 测试) / `intel-db`(search_cache.rs:44) /
`plugin-registry`(checksums.rs:19 + source/{archive,git,http_api,mcp_server}.rs) /
`tool-engine`(8 处 src + 10 处 tests) / `tool-registry`(bin/rp-tool.rs:556) / `mcp-server` / `wsw-runtime`。
下沉会把 F4 变成跨 5 个 crate 的重构卡，且 `plugin-registry/src/lib.rs:57`
`pub use tool_registry::hash;` 是公开再导出，改动会破 API。**统一口径的事留给后续统一哈希卡**。

**口径一致性验证**（研发自验必须做，不能只靠读代码）：
```
tool-registry/src/hash.rs:13    sha2 → format!("{:x}", ...)
intel-db/src/object_store.rs:35 sha2 → format!("{:x}", ...)
wsw-message/src/cas.rs:94       sha2 → hex_lower(&Sha256::digest(bytes))
```
三处实现都是「SHA-256 + 小写 hex，无前缀」，本修法与之等价。已有口径测试：
`tool-registry` 的 `fips_vectors` 测试（`hash.rs` 内），向量当断言用。

**验收**：`cargo test -p resource-engine` 绿 + `python3 scripts/arch_dep_check.py` 报
`rule-violations=7 carried=7 stale-baseline=1`（此时必须 `--update-baseline` 收口）→ 收口后 `exit 0`。

---

### G-02 · `intel-db -> verification-engine`（挂账，批次 B1）

**声明位置**：`crates/intel-db/Cargo.toml:24-36` 的第 7 行（7 个上层引擎连写处）。
**使用点**：**仅 bin 层** — `crates/intel-db/src/bin/rp-report.rs:20-21`
```rust
use verification_engine::report::{EvidenceArtifactRef, build_plan_report};
use verification_engine::store::PlanStore;
```
该文件 567 行，是 CLI 组合层（把 plan + evidence 组装成报告）。**`src/` 下的 lib 代码零引用。**

**三判据**：① ✅ ② ✅（仓储 lib 不该承担报告 CLI 装配）③ ✅（把 `bin/rp-report.rs` 移到
L3/L4 侧的组合 crate 即可，lib 不动）。

**为什么本期不修**：`crates/intel-db/src/bin/` 共 9 个 bin、3,544 行（rp-batch-review 229 /
rp-db-migrate 35 / rp-doc 613 / rp-ingest 318 / rp-kc 764 / rp-manifest 478 / rp-report 567 /
rp-skill-map 267 / rp-skill-ref-map 273）。搬 bin 会动 `[[bin]]` 段、CI 里的 `cargo run --bin`
调用点、以及 `PRODUCTION-*` 文档里的命令。**单独立卡（批次 B1），不塞进本卡。**

**期限**：V-01 拆分批次 B1 完成时。逾期未修 → 基线保持，`carried` 不变，但看板必须记阻塞。

---

### G-03 · `intel-db -> research-engine`（挂账，批次 B2）

**声明位置**：`crates/intel-db/Cargo.toml:24-36`。
**使用点**：`crates/intel-db/src/run_manifest.rs:24`
```rust
use research_engine::reproducibility::...;
```
注释声称「research-engine 只依赖 domain/serde/jsonschema/sha2，不依赖任何存储 crate，故
intel-db → research-engine 不构成回路（Cargo 已验）」。

**这条注释是 F4 要纠正的典型口径**：无环 ≠ 方向正确。`intel-db` L1 依赖 L2，与对方有没有
回指无关。

**三判据**：① ✅ ② ✅（仓储层不该知道「可复现性契约」的实现来源）③ ✅（把
`reproducibility` 的**契约类型**下沉到 L0 `domain`，`research-engine` 实现它；或 `intel-db`
只存 manifest 数据不自证可复现）。

**期限**：V-01 拆分批次 B2。

---

### G-04 · `intel-db -> report-engine`（挂账，批次 B2）

**声明位置**：`crates/intel-db/Cargo.toml:24-36`。
**使用点**：`crates/intel-db/src/maintenance.rs:97`、`crates/intel-db/src/report_repo.rs:58`
（`report_engine::validate_ir`）。

**三判据**：① ✅ ② ✅（仓储校验报告 IR 合法性 = 借用上层的验证器）③ ✅（
`validate_ir` 的 schema 校验规则下沉，或仓储只存不校验、校验在 report-engine 侧做）。

**期限**：V-01 拆分批次 B2。

---

### G-05 · `intel-db -> document-router`（挂账，批次 A）

**声明位置**：`crates/intel-db/Cargo.toml:24-36`。
**使用点**：`crates/intel-db/src/parser.rs:477, 558-561, 692`
（`document_router::Router` / `RouterManifests::from_dirs` / `RouterConfig` / `RouteStatus`）。

**三判据**：① ✅ ② ✅ ③ ✅（F1 04 §3.2 已指：`PodmanParserProvider` 与 trait 分离，改成
`intel-db` 持 `&dyn ParserProvider`，实现在 L2/L3 装配注入）。

**期限**：V-01 拆分批次 A（与 G-06/G-07/G-08 同批，因为这四条共同构成 V-01 的
`src/` 侧依赖，必须一起用 trait 注入拆）。

---

### G-06 · `intel-db -> tool-engine`（挂账，批次 A）

**声明位置**：`crates/intel-db/Cargo.toml:24-36`。
**使用点**：`crates/intel-db/src/embed_worker.rs:19-23`（`use tool_engine::adapter::{...}`、
`use tool_engine::Engine`）、`gov_worker.rs:17-21`（同款）。

**三判据**：① ✅ ② ✅ ③ ✅（`EmbeddingDispatch` / `GovernanceDispatch` trait 下沉，见
`01-layering-rules.md` 反例 1）。

**期限**：V-01 拆分批次 A。

---

### G-07 · `intel-db -> tool-registry`（挂账，批次 A）

**声明位置**：`crates/intel-db/Cargo.toml:24-36`。
**使用点**：`crates/intel-db/src/embed_worker.rs:19-23`、`gov_worker.rs:17-21`
（`use tool_registry::{Options, Registry}`）。

**三判据**：① ✅ ② ✅ ③ ✅（同上，随 G-06 一起解决：注册表只在派发实现侧需要）。

**期限**：V-01 拆分批次 A。

---

### G-08 · `intel-db -> runtime-gateway`（挂账，批次 A）

**声明位置**：`crates/intel-db/Cargo.toml:24-36`。
**使用点**：`crates/intel-db/src/embed_worker.rs:238-253`
（`runtime_gateway::HealthStore::open`、`Gateway::new`、`CommandProbe::podman()`）。

**三判据**：① ✅ ② ✅ ③ ✅（同 G-06：网关是派发实现侧的东西，仓储不该持有）。

**期限**：V-01 拆分批次 A。

---

## 3. 三档处置的取舍（为什么不全修，也不全挂）

| 档 | 内容 | 为什么 |
|---|---|---|
| 本期修 | G-01 | 1 个 Cargo.toml + 1 个函数，独立可验，能实证「基线只会变短」这个机制 |
| 批次 A（G-05~G-08） | 4 条 `intel-db` 的 `src/` 依赖 | 必须一起拆（trait 注入 + 拆 knowledge-store / knowledge-orchestrator），单拆一条会留半截架构 |
| 批次 B1（G-02） | `verification-engine` 仅 bin 用 | 搬 bin 即可，但牵动 9 个 bin / 3,544 行的 `[[bin]]` 与文档命令 |
| 批次 B2（G-03/G-04） | `research-engine` / `report-engine` 在 `src/` | 需下沉契约类型或校验规则，属真实重构 |

**不全修的硬理由**：V-01 档 A 要搬 4,423 行并拆 4 个文件的 write/read 部分，其中
`search.rs` 的 SQL 谓词**必须留在 store**（权限前置在 SQL 内）。这不是 F4 一张卡的能量，
硬塞进来会让 F4 从「立约束」变成「做重构」，而约束立不起来的话重构完还会长回去。

## 4. 基线与「不得新增」的机制

`dependency-baseline.json` 的 `entries[]` 就是当前现存违规（原始 8 条 → G-01 收口后 7 条）。
检查器两侧都判失败（见 `02` §4）：

- 出现基线外的新一条 → `R-BASELINE-NEW` → exit 1
- 修完不收口 → `R-BASELINE-STALE` → exit 1

`--update-baseline` 只重算 `edge` / `rule`，保留 `disposition` / `owner` / `deadline` / `note`。
所以「挂账 + 期限」是**字段级持久**的，不会被一次刷新冲成空。

**G-01 收口动作（已由 `4568eb54` 完成，留作后来人照抄的模板）**：
```bash
python3 scripts/arch_dep_check.py                 # 预期 rule-violations=7 carried=7 stale-baseline=1 → exit 1
python3 scripts/arch_dep_check.py --update-baseline
python3 scripts/arch_dep_check.py                 # 预期 baseline=7 → exit 0
git add docs/architecture-3.0/audit-f4/dependency-baseline.json crates/resource-engine/
```
「修好了必须收口」这条要写进研发的开工包，否则它会当成假红去关掉检查。

> 后续每消化一条挂账，重复同一套动作，基线就再少一条（7→6→…）。
> 数字变化**不需要改检查器，也不需要改验收探针**——探针判据是自洽的
> （`rule-violations == baseline == carried`，且 `new/stale-baseline/stale-contract` 全 0），
> 只有本表、`README §4`、`02 §6` 的输出块要同步。

## 5. 本卡的验证缺口（已声明，不是遗漏）

1. **`R-OWNER-DIR` 未单独做负控**。构造它需要「正向跨层 + core→domain」的边，当前
   29 个 crate 里没有现成组合（四个 domain 包都在 L4，任何 core 依赖它们会先被
   `R-LAYER-DIR` 报出）。补法是新建 `crates/zz-core`(L2/core) → `crates/zz-dom`(L1/domain)。
   其余六条规则族各有负控：NEG-1（层间反向 + L0 不纯）、NEG-2（同层未签约）、
   NEG-3（基线漂移）、NEG-3b（收口）、NEG-4（契约漂移）、NEG-5（未登记 crate）。
2. **CI 未真跑过**。本机无 `target/`，`cargo test` 跑不了；检查器本身只读 manifest，
   不依赖 target。CI 接入的正确性靠「步骤位置 + 命令与本地一致」保证，首次 push 后验。
3. NEG-5 抓到的 `same_layer` 崩溃已修（未登记包不再抛 `TypeError`），见 `02` §7 NEG-5 注。

4. **G-01 落地与方案稿的两处偏差已核对**（见 §2 G-01「实际落地」）：`sha2` 走 workspace
   钉版（比方案稿 `"0.10"` 更严）+ 函数体用 `{byte:02x}` 循环（与参考实现逐字节等价）。
   判定：**采纳**，不要求返工。`resource-engine` 内没有 `insert_citation_evidence` /
   `verify_citation_evidence` / `sha256_hex` 的直接单测，外部覆盖只有
   `plugin-runtime/tests/sk1_extended_ingest.rs:501-503`（`v.excerpt_ok`）——
   这条覆盖证明的是「写进去的 excerpt_sha256 能被 verify 复核」，即哈希值自洽，
   但**不能区分实现改错却两边一致**（比如两边都漏了 update）。补法是给
   `resource-engine` 加一条 FIPS 向量断言（`sha256_hex(b"abc")` 的已知值），
   归到统一哈希卡，不与本卡阻塞。

## 6. 不在本卡范围（F1 其他违规，另有归属）

| 编号 | 内容 | 归属 |
|---|---|---|
| V-03 | `plugin-orchestrator` 承接 V-01 传导 | 随 V-01 批次 A |
| V-04 | `wsw-runtime` 18,072 行 5 子域 | F6/F7 |
| V-06 | RTIS 检索四套实现 | F5（L2 契约） |
| V-07 | 51 manifest 唯一 id 中 49 未入库 | 数据治理，非架构卡 |
| V-08 | `research-engine` 七能力全 mock | 功能缺口，非依赖方向 |
| V-09 | 检索 Rust/Python 双实现 | F5（L2 契约） |
| V-10 | manifest 绝对路径污染（必修仅 2 处） | 配置治理，可独立小卡 |
| O-02 | `unified-search -> intel-db` 观察项 | V-01 拆完重算 |

这些**不是分层违规**（判据 ①②③ 不全成立或不适用），登记在此仅为「不丢」，不占基线名额。
