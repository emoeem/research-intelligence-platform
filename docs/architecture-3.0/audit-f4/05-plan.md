# 05 · 方案正文（F4 依赖方向约束）

归属：REQ-2026-001 / 卡 t-dd019cf5（F4）｜方案稿：`f4-a1`（方案 A · CI 挂 Python 标准库检查器 + 违规基线）
配套：`01-layering-rules.md`（a1）、`02-static-check.md`（a2）、`03-violation-registry.md`（a3）、`04-history-retrieval.md`（c-history）

本文是**方案轮的定稿正文**，回答「为什么这么做、边界在哪、交给下一棒要什么」。
实施细节在 01–04，本文不重复它们的具体表格，只钉决策与交接。

> **执行后状态（2026-12-04 评审轮追加）**：本文第 1 节的测量数字是**方案写就时的快照**，
> 保留不改（否则失去「方案基于什么事实做出」的可追溯性）。执行后的事实是：
> G-01 已由提交 `4568eb54` 修掉并收口，`crate-edges` 113→112、`judged` 116→115、
> 基线 8→7 条（全为挂账）。当前稳定态见 `README §4` 与 `02 §6`；逐条处置见 `03`。
> 第 10 节「给研发的开工包」已成历史记录，其中「预期 exit 1 / stale-baseline=1」那两步
> 是按未修复态写的，实际执行顺序正确（先红后收口）。

---

## 1. 现状与改动边界

### 1.1 现状（实测，非引用）

| 事实 | 数值 | 取证命令 |
|---|---|---|
| workspace 成员 | 29 | `python3 scripts/arch_dep_check.py`（`packages=29`） |
| crate 内依赖边 | 113（normal 105 + dev 8） | 同上（`crate-edges=113 byKind={'normal': 116, 'dev': 8}`，116 = 105 crate normal + 11 py normal） |
| 参与判定的边 | 116 | `judged=116` |
| 同层 normal 边 / 已签约 | 18 / 18 | `same-layer=18 contract=18` |
| 现存分层违规 | 8 | `rule-violations=8`（**F1 只数到 7**，第 8 条 `resource-engine -> tool-registry` 是本卡新增登记） |
| 检查器耗时 | < 1s（a2 探针含 6 次子进程共 400ms） | `studio_test_run` 实测 |

上游 F1 的结论已把「分层表 + 8 条违规」做出来了，**缺的是执行机制**：
`crates/intel-db/Cargo.toml:24-36` 的 7 条反向依赖至今在库，其中 `:32` 的注释把
「不构成 Cargo 回路」当成合法理由。Cargo 只保证无环，不保证方向。

### 1.2 本卡改什么

| 新增/修改 | 路径 | 性质 |
|---|---|---|
| 新增 | `scripts/arch_dep_check.py`（579 行） | 检查器本体，纯标准库 |
| 新增 | `docs/architecture-3.0/audit-f4/layers.json` | 分层与契约数据（唯一权威） |
| 新增 | `docs/architecture-3.0/audit-f4/dependency-baseline.json` | 8 条违规基线 |
| 新增 | `docs/architecture-3.0/audit-f4/{README,01,02,03,04}.md` | 规则 / 检查器 / 登记 / 检索 |
| 新增 | `docs/architecture-3.0/audit-f4/verify/f4_acceptance_probe.py`（286 行） | 验收探针 |
| 修改 | `.github/workflows/ci.yml`（+8 行） | `rust` job 在 `cargo test` 前插入检查步骤 |

### 1.3 本卡不改什么（硬边界）

1. **不动任何 crate 源码与依赖声明**。8 条违规里 7 条挂账、1 条（G-01）留给下游首个提交，
   F4 自身提交不含 `crates/` 任何改动。理由见 §8 取舍：把「立约束」和「做重构」混在一张卡，
   重构卡一延期约束就立不起来。
2. **不判定「同质职责」「可消除」两条判据**（F1 04 §4.0 的 ②③）。机器只判 ①（及可机器化的
   派生：归属轴、地基不纯、契约缺失、基线漂移）。②③ 由 `03` 的人判栏承担——这条分工必须
   在评审时确认，否则检查器绿了会被读成「架构没问题」。
3. **不覆盖 V-03/V-04/V-06/V-07/V-08/V-09/V-10/O-02**（`03` §6 已逐条给出归属）。
4. **不碰** `platform*.db`、`integrations/rtis/knowledge.db`（需求侧只读约束）。
5. **不引入新的构建入口**（Makefile / justfile / pre-commit / xtask 都没有，本卡不新造）。

---

## 2. 数据模型与迁移

本卡没有数据库变更，但有两份**受版本管理的配置数据**，它们是检查器的输入契约。

### 2.1 `layers.json`

```
{
  "version": 1,
  "crates":   { "<package name>": {"layer": 0..4, "owner": "core|domain", "note": "..."} },
  "pythonModules": { "<module id>": {"layer": .., "owner": .., "path": "workers/python/xxx.py"} },
  "sameLayerContract": [ {"edge": "a -> b", "layer": 2, "reason": "...", "since": "..."} ],
  "devEdges": [ {"edge": "a -> b", "reason": "..."} ]
}
```

- 键是 **`[package] name`**，不是目录名。唯一例外：`tests/Cargo.toml` 的 package name 是
  `rp-eri-parity`，目录叫 `tests`。检查器靠 reading members 再取 package.name 配对。
- `reason` 字段是**强制语义**：必须写清「前者需要后者的什么」。写「历史原因」「先例」
  一律不接受——这正是 `crates/resource-engine/Cargo.toml:16-17`「同款先例」的病根（`04` §2 已推翻）。
- `devEdges` 只登记不判（F1 04 §2.2：dev-dep 环允许）。

### 2.2 `dependency-baseline.json`

```
{
  "version": 1,
  "note": "...",
  "violations": [
    {"edge": "src -> dst", "rule": "R-LAYER-DIR",
     "disposition": "本期修复|挂账", "owner": "...", "deadline": "...", "note": "..."}
  ]
}
```

**人工字段与机器字段分离**：`edge`/`rule` 由 `--update-baseline` 重算，
`disposition`/`owner`/`deadline`/`note` 永不被脚本覆盖（已实测：刷新后 8 条的四个字段原样保留）。

### 2.3 迁移

- **无存量数据迁移**。`layers.json` 与基线都是本卡新建。
- 迁移路径已预置：`--update-baseline` 是唯一的基线变更入口，且只用于「违规被修好之后的收口」，
  不允许用它「刷白」新增违规——新增违规在刷新前就已经让检查器 exit 1，刷新只会把它写进基线，
  而这一点由评审与 `03` §4 的四步收口流程约束（见 §4 失败与回滚）。
- `version` 字段留作将来 schema 演进；当前唯一合法值是 `1`，检查器读到别的值按数据错误 exit 2。

---

## 3. 接口契约

### 3.1 CLI 契约（`scripts/arch_dep_check.py`）

| 参数 | 语义 | 默认 |
|---|---|---|
| `--root PATH` | 仓库根，用于对副本跑负控 | 脚本父父目录 |
| `--layers PATH` | 分层数据 | `<root>/docs/architecture-3.0/audit-f4/layers.json` |
| `--baseline PATH` | 违规基线 | `<root>/docs/architecture-3.0/audit-f4/dependency-baseline.json` |
| `--json` | 机器可读输出 | 关 |
| `--update-baseline` | 按当前实测重算基线（保留人工字段） | 关 |
| `--strict-dev` | 把 dev/build 边也纳入判定 | 关 |

**退出码契约**（这是 CI 唯一依赖的东西）：
`0` 通过（无新增、无漂移、契约无缺）｜`1` 判定失败（有新增违规 / 基线漂移 / 契约漂移 / 未登记包）｜
`2` 数据文件缺失或格式错误（`[arch_dep_check]` 前缀消息）。

**`--json` 输出形状**（被 §7 探针与将来的报表消费）：
`{ok, repoRoot, packages, edges{total,normal,dev,build,judged}, sameLayerEdges,
baselineEntries, findings[], summary{violations,stale}}`。

### 3.2 规则码契约

8 个 code 见 `README.md` §2 表格。**判定顺序固定**：未登记包 → L0 不纯 → 层间反向 →
同层未签约 → 归属反向；同层边一旦签约，**不再叠加归属规则**（否则
`plugin-registry(L2/core) -> tool-registry(L2/core)` 会被报两次）。
外层 finding 的 code 一律是 `R-BASELINE-NEW`（`apply_baseline` 只判「在不在基线里」），
真实归因在 `detail`；要原始 code 看 `--json` 的 `findings[].rule`。这条语义写进了 `02` §7 NEG-2 注。

### 3.3 CI 契约

`.github/workflows/ci.yml` 的 `rust` job，步骤位置在「缓存 cargo」之后、「测试（离线 vendored）」之前：

```yaml
      - name: 依赖方向约束（F4 静态检查）
        run: python3 scripts/arch_dep_check.py
```

契约含义：**这个步骤红 = 分支不能被合并**。它只读 manifest，不依赖 `target/`，
所以不需要等 29 个 crate 编译完。

### 3.4 Python worker 侧契约

检查器识别 `pythonModules` 里登记的模块的 `from X import` / `import X` 同名导入（11 条边，
其中跨层 0 条、同层 1 条 `catalog_worker -> parsing_worker` 已签约）。
`importlib` 动态导入、`__import__` 不认——写进 `02` §8 已知局限。

---

## 4. 失败与回滚

### 4.1 失败语义（四种红，处置不同）

| 红 | code | 谁的问题 | 处置 |
|---|---|---|---|
| 出现第 9 条违规 | `R-BASELINE-NEW` | 写代码的人 | 改代码方向；确需引入则走评审 + `--update-baseline`（会留 diff） |
| 违规修好但没删基线 | `R-BASELINE-STALE` | 修代码的人 | 跑 `--update-baseline` **并提交基线**（收口四步见 `03` §4） |
| 契约还在但边没了 | `R-CONTRACT-STALE` | 改依赖的人 | 删 `sameLayerContract` 对应条目 |
| 新包没登记 | `R-UNKNOWN-CRATE` | 新建 crate 的人 | 补 `layers.json`（未覆盖 = 无约束，必须补） |

### 4.2 检查器自身失败（fail-closed）

`layers.json` / `dependency-baseline.json` 缺失或坏 → exit 2，**不是 exit 0**。
这是刻意选择：宁可挡住，不可静默放行。本卡此前实测过一次真崩（NEG-5 抓到
`same_layer` 对未登记包抛 `TypeError`），修法是把崩溃变成 `R-UNKNOWN-CRATE` 的显式 finding，
**而不是 try/except 吞掉**——吞掉会让「新包未覆盖」变成永久静默。

### 4.3 回滚

| 场景 | 回滚动作 |
|---|---|
| 检查器在 CI 上误红（本机绿、CI 红） | `git revert` 那 8 行 CI 步骤即可解耦，检查器与数据留在仓库不生效 |
| 基线被误刷 | `git checkout HEAD~1 -- docs/architecture-3.0/audit-f4/dependency-baseline.json`（人工字段在同文件里，跟着回来） |
| 分层表判错（把合法边判成违规） | 改 `layers.json` 的 `sameLayerContract` 追加条目（**不是**改检查器代码） |
| 整卡回退 | 单 commit `50007a86`，`git revert 50007a86` 无副作用（未改任何 Rust 源码） |

**回滚成本评估**：全部改动集中在 1 个脚本 + 6 个文档 + 1 份 CI 步骤，没有任何 crate 编译产物或
数据迁移耦合，回滚后仓库仍可正常 `cargo build`。

---

## 5. 并发与幂等

- **并发：不适用**。检查器只读 29 个 `Cargo.toml` 与 12 个 Python 模块，无共享可变状态、
  无网络、无锁。CI 同一个 job 内串行执行，多分支并行时各读各自的树。
- **幂等：适用，且已实测**。同一棵树重复跑输出逐字节一致（finding 排序由 `Edge(frozen, order=True)`
  的字段序决定，输出稳定）。`--update-baseline` 重复执行结果收敛：第一次刷新后第二次跑
  findings 为空、退出码 0（此性质是 `03` §4 收口流程的前提）。
- **写入竞争**：`--update-baseline` 是唯一写操作，写的是仓库内 JSON，走 git 的正常冲突解决；
  没有「两个 CI job 同时写同一文件」的路径（该步骤只在 `rust` job 跑一次）。

---

## 6. 性能与容量

- **实测**：29 包 / 113 crate 边 / 11 Python 边，单次 < 1s（a2 探针含 6 次子进程共 400ms）。
  相对 CI 的 45 分钟 timeout 可忽略。
- **复杂度**：O(成员数 × 依赖表条目)。解析 `tomllib` 是 O(文件大小)。
  1000 个包的线性外推仍是秒级，不需要容量规划。
- **不做缓存**：manifest 解析本身就是毫秒级，加缓存只会引入失效 bug。
- 注意：本机**没有 `target/`**，所以任何依赖编译的检查在这里跑不了；选择「只读 manifest」
  本身也是性能与可执行性的双重收益。

---

## 7. 兼容与灰度

- **运行环境**：Python ≥ 3.11（用 `tomllib`，标准库）。实测本机 3.14.10 通过；
  CI 的 `rust` job 用 `ubuntu-latest` 自带 python3，`security` job 已有
  `python3 scripts/rip_quality_repo_scan.py` 先例，不新增 setup 步骤。
- **仓库兼容**：不改任何 crate 的 `Cargo.toml` 与源码 → 现有构建、`cargo test`、`cargo clippy`
  行为完全不变。新增步骤只在 `cargo test` 之前多了 < 1s。
- **灰度（等效）**：没有「观察期开关」，但**基线机制自带灰度效果**——现存的 8 条违规不会让 CI 红，
  只有第 9 条才会红。也就是说上线当天对主干的净效果是「无感」，约束从第 9 条起生效。
  这比加一个 `continue-on-error: true` 观察期更可靠：后者容易忘记摘掉。
- **回退兼容**：`git revert 50007a86` 后无残留（见 §4.3）。

---

## 8. 备选方案与取舍

### 8.1 主方案三选一（已登记为设计三稿）

| 稿 | 方案 | 成本 | 拒/取理由 |
|---|---|---|---|
| **f4-a1（定案）** | CI 挂 Python 标准库检查器 + 违规基线 | 低（1 脚本 + 2 JSON + 1 CI 步骤） | 零新增依赖、秒级、无需编译、能被研发本地一条命令自验 |
| f4-a2 | Rust 侧 xtask 检查器 | 高 | 仓库无 xtask/Makefile 先例，需新增 vendor 依赖或手写 toml 解析；且要么进 `cargo test` 拖慢，要么再开一个入口 |
| f4-a3 | 只写文档 + 人工批次台账 | 最低 | 不满足 a2（「接入构建流程」），且 `04` §3 已证明人工台账会腐化：`plugin-runtime` 保留两段方向注释是正面例子，`intel-db` 7 条无登记理由是反面例子 |

### 8.2 子取舍（每条都有代价，写清楚）

1. **`dev`/`build` 边不判**：代价是 `tool-engine --dev--> runtime-gateway` 这类真正反向的
   dev 边留在库里。理由：F1 04 §2.2 已定 dev-dep 环是测试装配需要。提供 `--strict-dev` 兜底。
2. **基线双向失败（NEW + STALE）**：代价是「修好违规」也要改文件才能绿，容易被当假红。
   理由：只判 NEW 会让基线变成永久豁免，`03` §4 因此把收口写进研发开工包。
3. **G-01 修法选「直用 sha2」而不是「sha256_hex 下沉 L0」**：
   - 下沉方案要动 `tool_registry::hash::sha256_hex` 的 60+ 处引用与 5 个 crate 的依赖声明；
   - 直用方案只改 `crates/resource-engine/Cargo.toml` 一行 + `src/sqlite.rs:376-378` 五行；
   - 代价是仓库保留三份 `sha256_hex` 实现（`tool-registry/src/hash.rs:13`、
     `intel-db/src/object_store.rs:35`、`wsw-message/src/cas.rs:94`），哈希口径统一另开小卡。
   → 本次选后者，把「统一哈希口径」登记为后续项（`03` G-01 note 已写）。
4. **不判 `R-OWNER-DIR` 的单独负控**：代价是一条规则没有独立红的证据。
   理由：当前 29 个 crate 里构造不出「正向跨层 + core→domain」的现成组合
   （四个 domain 包都在 L4，任何 core 依赖它们会先被 `R-LAYER-DIR` 抢报）；
   `03` §5 已声明，补法（新建 `crates/zz-core`(L2/core) → `crates/zz-dom`(L1/domain)）留给后续。
5. **不判定 F1 的 ②③ 判据**：代价是「方向对了但职责仍混」的情况检查器看不见。
   理由：这两条需要人判，机器化会引入大量假红。

### 8.3 被否掉的替代做法

- 用 `cargo metadata` 当数据源：vendor 里没有 `cargo_metadata` crate，且干净 clone 无 `target/`
  时也要先跑 metadata（要解析 29 个 manifest 才能出 metadata，等于绕一圈）。
- 用 `cargo` 的 `[workspace.dependencies]` 表判：只有 16/29 个内部 crate 在那儿声明，
  其余 13 个用 `{ path = "../x" }` 直写，只看表会漏掉一半边（`01` 反例 7 就是讲这个）。
- 加 `.pre-commit-config.yaml`：仓库无此先例，且需要每人装 hook，覆盖率不可控。

---

## 9. 给测试的预习（每条验收条件的层级与理由）

| 验收 | tier | 理由 |
|---|---|---|
| a1 文档化方向 + 反例清单 | **unit** | 纯文档断言（章节存在、7 条反例齐全、每条带错误/正确写法对照），用进程内探针读文件判定，无外部依赖。已在卡上登记为可执行用例（`f4_acceptance_probe.py a1`）。 |
| a2 静态检查接入构建 + 插入即失败 | **integration** | 要跨三处取证：`ci.yml` 里步骤存在且顺序在 `cargo test` 之前、检查器能对副本跑、插入违规边后 exit≠0。探针内部会建 `/tmp` 副本跑 6 次子进程（`-a2` 400ms）。 |
| a3 现存违规全登记 + 不得新增 | **integration** | 要交叉核对 `layers.json`/基线/实测三方一致，并对副本做「删一条基线」「插一条违规」两次变异。 |
| c-history 历史结论检索 | **unit** | 纯文件内容判定（沿用/推翻/无命中三节存在，且推翻条目给出了原结论与新口径对照）。 |
| 四合一 | **e2e** | 四条子命令串联，一次跑完验证「交付整体成立」。 |

**e2e 不需要真浏览器**：本卡没有 Web 页面/路由改动。卡上 e2e 用例是「四条验收一起跑」，
不冒充 UI 端到端。

**测试的独立复验建议**（不要只信本卡的探针）：
1. `git checkout 50007a86` 后 `python3 scripts/arch_dep_check.py` 应 exit 0；
2. 手工把 `crates/resource-engine/Cargo.toml` 里随便加一条 `domain` 之外的跨层依赖 → 应 exit 1，
   **且**报出的是 `R-BASELINE-NEW`（不是别的 code）；
3. 从基线里手删一条 → 应 exit 1；
4. 还原后 exit 0。三条都不需要编译。

---

## 10. 给研发的开工包

### 10.1 待改动文件清单（只有 G-01，本卡只立约束不修）

| 文件 | 动作 | 行 |
|---|---|---|
| `crates/resource-engine/Cargo.toml` | 删除 `tool-registry` 依赖行 + 其上方两行注释 | 见 `03` G-01 |
| `crates/resource-engine/src/sqlite.rs` | `tool_registry::hash::sha256_hex(data)` → 就地实现（`sha2::{Digest, Sha256}` + 手写 hex） | 376–378 |
| `docs/architecture-3.0/audit-f4/dependency-baseline.json` | `--update-baseline` 自动改（8 → 7） | 全文件 |

### 10.2 实现顺序（每步自验）

1. 改 `Cargo.toml` 与 `sqlite.rs` → `cargo test -p resource-engine --offline`
   （**注意**：本机无 `target/`，首次会编译 29 个依赖，耗时长；如无编译环境，至少跑
   `cargo metadata --offline --no-deps` 确认 manifest 合法）。
2. `python3 scripts/arch_dep_check.py` → **预期 exit 1，`stale-baseline=1`**
   （这是正确行为，不是假红）。
3. `python3 scripts/arch_dep_check.py --update-baseline` → 基线变 7 条，`disposition` 等人工字段保留。
4. `python3 scripts/arch_dep_check.py` → **预期 exit 0，`baseline=7`**。
5. `git add crates/resource-engine docs/architecture-3.0/audit-f4/dependency-baseline.json` 一起提交
   （**代码与基线必须同一个 commit**，否则中间态 CI 红）。

### 10.3 风险与确认人

| 风险 | 影响 | 确认人 |
|---|---|---|
| 研发把 `stale-baseline` 当假红，直接关掉 CI 步骤 | 约束失效，回到「无机制」状态 | 架构师（评审时必看 CI 步骤是否还在） |
| 哈希口径分叉（三份 `sha256_hex` 并存） | 同一内容在不同 crate 得出不同 digest（若 hex 大小写或 padding 不一致） | 架构师，另开小卡统一 |
| 批次 A（G-05~G-08）被无限期推迟 | 7 条挂账变永久 | 需求负责人（批次 A 已绑到 V-01，需在 V-01 排期里） |
| `R-OWNER-DIR` 无独立负控 | 该规则万一写错无人知 | 架构师（`03` §5 已声明缺口） |
| CI 首次真跑（本机无 `target/`） | 步骤位置/环境差异导致首推可能红 | 研发（首推后看一次日志，红了贴出来） |

### 10.4 交接给下一棒的一句话

> 约束已经落地并且实测能红能绿；剩下的是「把 7 条挂账按批次消化 + 修掉 G-01 后按四步收口」。
> 别动检查器的判定规则——要改判据改 `layers.json`，要改豁免走基线，两者都留 diff。
