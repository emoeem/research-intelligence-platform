# 02 · 静态检查器与构建接入

对应验收：**a2**「依赖方向静态检查接入构建流程：人为插入一条违规依赖时构建/检查失败，移除后通过；两次输出都贴出」

---

## 1. 为什么是脚本而不是编译期 lint

三个硬约束决定了形态：

1. **不引新依赖**。`vendor/` 里没有 `cargo_metadata` crate；要做同一件事必须新 vendor 一个
   解析 `cargo metadata` 的 crate，或手写同样逻辑。而 `tomllib` 是 Python 3.11+ 标准库，
   CI 的 `rust` job 跑在 ubuntu-latest 上，`python3` 现成（`security` job 第一条命令就是
   `python3 scripts/rip_quality_repo_scan.py`，已有先例）。
2. **仓库没有 build hook**。根目录无 `Makefile` / `justfile` / `.pre-commit-config.yaml` /
   `xtask`。唯一能挂的构建流程是 `.github/workflows/ci.yml`。
3. **本机/CI 都不保证有 `target/` 缓存**。用「让 `cargo build` 失败」当判据，在干净 clone 上
   要先完整编译 29 个 crate 才能得到结论；脚本读 29 个 `Cargo.toml` 是毫秒级。

所以：**Python 标准库脚本 + CI job 一步**，判据是「脚本退出码非 0」。

## 2. 数据源：不信 `cargo metadata`，直读 manifest

`cargo metadata --no-deps` 会做 feature 解析和 target 过滤，输出的是**解析后**的图；
本卡要的是**声明层**的方向（`[dependencies]` 里写了什么），而且：

- 29 个 crate 里只有 16 个在 `[workspace.dependencies]` 有声明，其余 13 个用
  `{ path = "../x" }` 直写。只看 workspace 表会漏掉一半。
- 本机实测 `cargo metadata` 报 0 条 optional / 0 条 target-specific 内部边，
  但检查器仍实现这三类分支作防回归。

采集逻辑（`scripts/arch_dep_check.py`）：

```
collect_members()      根 [workspace].members → 逐目录读 [package].name
workspace_path_deps()  [workspace.dependencies] 里带 path = 的名字集合
_iter_dep_tables()     dependencies / dev-dependencies / build-dependencies
                       + [target.<cfg>.dependencies] 变体
_dep_kind()            section 前缀 → normal / dev / build
内部边三级判定          (a) path 解析后落在成员目录
                       (b) workspace = true 且名字在 ws_paths ∪ member_names
                       (c) 名字直接撞成员名（29 包全 publish = false，不会取到 registry 同名）
```

`package = "..."` 改名的依赖按 `package` 值匹配成员名，`site` 记声明位置（`crates/x/Cargo.toml`）。

Python worker 侧用正则扫 `workers/python/**/*.py` 的 `from X import` / `import X, Y`，
只认 `layers.json.pythonModules` 登记的模块名，边 key 加 `py:` 前缀。

## 3. 规则编号与判定顺序

| Code | 判什么 | 失败条件 |
|---|---|---|
| `R-UNKNOWN-CRATE` | 出现分层表外的包 | 新 crate 没进 `layers.json` |
| `R-FOUNDATION-IMPURE` | `layer=0` 依赖任何 `layer>0` | 地板不自持 |
| `R-LAYER-DIR` | `layer(src) < layer(dst)` | 方向逆序 |
| `R-SAMELAYER-UNSIGNED` | 同层边不在 `sameLayerContract` | 未签约的同层依赖 |
| `R-OWNER-DIR` | `owner=core` 依赖 `owner=domain` | 通用内核被产品线绑死 |
| `R-BASELINE-NEW` | 实测违规但基线无此条 | **新增违规** |
| `R-BASELINE-STALE` | 基线有此条但实测已不违规 | 基线漂移（要求收口） |
| `R-CONTRACT-STALE` | 契约登记但已无此边 | 契约漂移 |

判定顺序（`find_violations`）：`未知 → L0 不纯 → 层间反向 → 同层未签约 → 归属反向`。
同层签约后**不再叠加归属规则**——否则 `plugin-registry(L2/core) → tool-registry(L2/core)`
会被重复报两次。

## 4. 基线语义（三种都算失败，这是关键设计）

`dependency-baseline.json` 存的是**违规边**，不是全部依赖边。这条边界必须守住：

- 基线膨胀成「所有边都在里面」时，`R-BASELINE-NEW` 永远不触发，检查器变成快照对比器。
- 基线只收违规时，`carried` 数就是「技术债余额」，`new` 数就是本期违约。

两个方向都判失败：

| 场景 | 结果 | 为什么要失败 |
|---|---|---|
| 出现基线外的违规 | `R-BASELINE-NEW` | 新增即违约（a2/a3 核心） |
| 基线登记但已修好 | `R-BASELINE-STALE` | 否则基线成了永久豁免，修完了也没人删 |

第二条容易被忽略，但它才是让基线**只会变短**的机制。修完不删基线 → CI 红 → 逼你
`--update-baseline` 收口。

`--update-baseline` 只重算 `violations[].edge/rule`，**保留** `disposition` / `owner` /
`deadline` / `note` 四个人工字段——否则每次更新都会把人工研判冲掉。

## 5. 接入构建流程

### 5.1 CI（已落地）

`.github/workflows/ci.yml` 的 `rust` job 在「缓存 cargo」与「测试（离线 vendored）」之间插入：

```yaml
      - name: 依赖方向约束（F4 静态检查）
        # 判据：docs/architecture-3.0/audit-f4/01-layering-rules.md
        # 分层与契约数据：docs/architecture-3.0/audit-f4/layers.json
        # 违规基线：docs/architecture-3.0/audit-f4/dependency-baseline.json
        # 基线只收违规边：出现基线条目之外的违规即失败；基线条目已修好而未收口也失败
        run: python3 scripts/arch_dep_check.py
```

放在这个位置的理由：在 `cargo test` 之前，架构问题比单测失败更早暴露，且它只读 manifest，
秒级完成，不给 45 分钟 timeout 增加压力。

### 5.2 本地（研发自验）

```bash
python3 scripts/arch_dep_check.py            # 人读输出
python3 scripts/arch_dep_check.py --json     # 机器读
python3 scripts/arch_dep_check.py --root /tmp/neg   # 对副本跑（负控用）
```

## 6. 本机基线输出（2026-12-04，工作树 REQ-2026-001-04-dd019cf5）

```
packages=29  crate-edges=112  py-edges=11  byKind={'normal': 115, 'dev': 8}  judged=115
same-layer=18  contract=18  baseline=7
rule-violations=7  carried=7  new=0  stale-baseline=0  stale-contract=0
已登记（挂账/本期修复，放行但必须可见）：
  [R-LAYER-DIR/挂账] intel-db -> document-router 期限 V-01 批次 A
  [R-LAYER-DIR/挂账] intel-db -> report-engine 期限 V-01 批次 B2
  [R-LAYER-DIR/挂账] intel-db -> research-engine 期限 V-01 批次 B2
  [R-LAYER-DIR/挂账] intel-db -> runtime-gateway 期限 V-01 批次 A
  [R-LAYER-DIR/挂账] intel-db -> tool-engine 期限 V-01 批次 A
  [R-LAYER-DIR/挂账] intel-db -> tool-registry 期限 V-01 批次 A
  [R-LAYER-DIR/挂账] intel-db -> verification-engine 期限 V-01 批次 B1
OK  依赖方向检查通过：无新增违规、无基线漂移、同层边全部签约
$ echo $?
0
```

> 这是 G-01 收口后的稳定态：`crate-edges` 112（删掉 `resource-engine -> tool-registry` 后从
> 113 减 1）、`judged` 115、基线 7 条全部是挂账项。收口前是 113 / 116 / 8 条（含 1 条本期修复）。
> **基线数字会随收口变化，不是常量**——所以下面 §7 的负控一律写成「相对当时的基线」，
> 不写死绝对条数。

## 7. 负控记录（a2 的「插入即失败」证据）

七次独立负控，全部在 `/tmp` 副本（`rsync -a --exclude target --exclude .git`）上做，
**原件带备份**。副本没有 `.git`，所以 `git checkout` 还原会静默失败——
还原一律用 `cp` 从工作树原件拷回，判据是回读 `contract=18 / rule-violations=7`。

### NEG-1 · 插入一条基线外的违规边

在 `crates/domain/Cargo.toml` 的 `[dependencies]` 末尾注入 `tool-registry = { workspace = true }`
（L0 地基 → L2 能力层）：

```
rule-violations=8  carried=7  new=1  stale-baseline=0  stale-contract=0
FAIL  发现 1 项：
  [R-BASELINE-NEW] domain -> tool-registry
      L0 地基 domain 依赖 L2 tool-registry（crates/domain/Cargo.toml[dependencies]）：地板必须自己站住；且基线里没有这条（新增即失败）
$ echo $?
1
```

还原后 `rule-violations=7 new=0` → **exit 0**。

### NEG-2 · 删掉一条同层契约（模拟「凭空多出来一条同层边」）

从 `layers.json.sameLayerContract` 移除 `tool-engine -> tool-registry`：

```
same-layer=18  contract=17  baseline=7
rule-violations=8  carried=7  new=1  stale-baseline=0  stale-contract=0
  [R-BASELINE-NEW] tool-engine -> tool-registry
      同层 L2 依赖未登记 sameLayerContract（crates/tool-engine/Cargo.toml[dependencies]）：同层边必须写明为什么可以互相看见；且基线里没有这条（新增即失败）
$ echo $?
1
```

补回后 exit 0。

> 契约条目的字段名是 **`edge`**（值是 `"a -> b"` 一条字符串），不是 `from` / `to`。
> 按 `from` 取会 `KeyError`——这是本卡负控时踩到的一处，写在这里免得下一个人重踩。

> 注：这条的 **finding code 是 `R-BASELINE-NEW`，真实成因在 detail 里**（同层未签约）。
> 原因：一切违规都走 `find_violations` → `apply_baseline` 的单通道，`apply_baseline`
> 只看「在不在基线里」，不看规则名。所以 `R-SAMELAYER-UNSIGNED` / `R-UNKNOWN-CRATE`
> 等出现在基线外时，外层 code 都是 `R-BASELINE-NEW`，detail 保留原始归因。
> 失败语义一致（都是 exit 1），不额外分流——多一个码只增加日志解析负担。
> 想只看原始归因，用 `--json` 读 `violations[].rule`（那里是原始 code）。

### NEG-3 · 基线条目已修好但没删（`R-BASELINE-STALE`）

G-01 已经修完并从基线移除，所以这条负控改成**反向注入**：把 `resource-engine -> tool-registry`
这一条重新塞回基线（模拟「修了没收口」）：

```
FAIL  发现 1 项：
  [R-BASELINE-STALE] resource-engine -> tool-registry
      基线登记仍在，但实测已不违规：请从基线删除并记账，否则基线会被当成永久豁免
$ echo $?
1
```

### NEG-3b · 收口流程本身（`--update-baseline`）

在 NEG-3 的漂移态下跑收口：

```
[arch_dep_check] 基线已重写：.../dependency-baseline.json（7 条违规）
$ echo $?
0
```

回读确认：条目 8→7、G-01 消失、人工字段原样保留
（`intel-db -> document-router | 挂账 | V-01 批次 A | note_len 102`）。
随后干净态 exit 0。

### NEG-4 · 契约还在但代码里的边已删（`R-CONTRACT-STALE`）

临时移除 `crates/tool-engine/Cargo.toml` 的 `tool-registry` 依赖，`sameLayerContract` 不动：

```
rule-violations=7  carried=7  new=0  stale-baseline=0  stale-contract=1
FAIL  发现 1 项：
  [R-CONTRACT-STALE] tool-engine -> tool-registry
      sameLayerContract 登记仍在，但代码里已无这条同层边：请删掉契约条目
$ echo $?
1
```

还原后 exit 0。这条与 NEG-2 对称：契约和代码不许单独动。

### NEG-5 · 新增一个未登记的 crate（`R-UNKNOWN-CRATE`）

新建 `crates/zz-probe`（`[dependencies] domain`）并加进 workspace members：

```
[arch_dep_check] FAIL  发现 1 项：
  [R-BASELINE-NEW] zz-probe -> domain
      分层数据里没有这个包（crates/zz-probe/Cargo.toml[dependencies]）：没覆盖就等于没有约束；且基线里没有这条（新增即失败）
$ echo $?
1
```

还原后 exit 0。

> **这条负控抓到一个真 bug**：首版检查器在 `same_layer` 统计里直接
> `int(book.meta(...)["layer"])`，遇到未登记包会 `TypeError: 'NoneType'` → traceback（exit 1
> 但不可读，且 `--json` 输出不出来）。已修成 `_same_layer()` 守卫：未登记包返回 `False`，
> 由 `R-UNKNOWN-CRATE` 单独报出。这就是负控的价值——不跑 NEG-5 就永远发现不了。

### 负控覆盖矩阵

| 失败的通道 | 覆盖 | 结果 |
|---|---|---|
| 新违规（跨层） | NEG-1 | exit 1 |
| 契约缺失（同层） | NEG-2 | exit 1 |
| 基线漂移（修了没收口） | NEG-3 | exit 1 |
| 收口流程（`--update-baseline`） | NEG-3b | exit 0，基线 8→7（人工字段保留） |
| 契约漂移（代码删了契约还在） | NEG-4 | exit 1 |
| 未登记新 crate | NEG-5 | exit 1 |
| 正常态 | 基线跑 | exit 0 |

七次全部实测，覆盖 `find_violations` 的六条规则族 + `apply_baseline` 的两侧 + 收口命令。
**G-01 收口后（基线 7 条）已把七条负控整套重跑一遍**，结论不变：NEG-1/2/3/4/5 各 exit 1、
NEG-3b exit 0、干净态 exit 0。判据都按「相对当时的基线条目数」写，不钉死 8。

探针侧另有三条负控（证明验收判据本身能红，不是只会绿）：
| 探针负控 | 做法 | 结果 |
|---|---|---|
| NEG-A | 把 G-01 塞回基线 | a3 exit 1（3 条断言失败，含「G-01 已从基线移除」） |
| NEG-B | 代码侧把 `tool-registry` 依赖加回 resource-engine | a3 exit 1（含「G-01 代码侧已无 tool-registry 依赖」） |
| NEG-C | 基线少登记一条 | a2 exit 1（含「干净态违规数 == 基线条目数」） |

**只剩 `R-OWNER-DIR` 未单独做负控**（要制造它必须让一个 core crate 依赖一个 domain crate
且方向正向，当前 29 个 crate 里没有这样的组合可用；形态与 NEG-1 同为「基线外新增」）。
这条记在 `03-violation-registry.md` §5。

## 8. 已知局限（写下来免得被当成保证）

1. **只判声明层**。`use` 语句层面的实际引用不查；`[dependencies]` 里写了但 `src/` 里
   从不 `use` 的边（如当前 0 条）会被当成真实依赖。
2. **看不到 trait object 装配**。L1 持 `&dyn EmbeddingDispatch`、L3 提供实现，静态图看不见，
   所以拆完 V-01 后检查器会变绿——这是对的，但不代表运行时装配没反向引用。
3. **不认识 `cfg` 条件依赖之外的构建脚本注入**。`build.rs` 里 `println!("cargo:rustc-link...")`
   这类隐式依赖不在图里（当前 0 个 build-dependencies）。
4. **Python 侧只认同名模块 import**。`importlib.import_module("parsing_worker")` 这类动态导入
   扫不到（当前实测 0 处）。
