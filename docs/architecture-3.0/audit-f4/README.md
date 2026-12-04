# F4 依赖方向约束（L1/L2 边界 + L3/L4 方向约束）

归属：REQ-2026-001 / 卡 t-dd019cf5（F4）
上游：F1 架构审计（`docs/architecture-3.0/audit-f1/`，主仓未跟踪区）
下游：F5（L2 契约）、F6/F7

## 0. 这一卡解决什么

F1 把 29 个 crate 分了四层并给出 8 条有效违规（04 §6），但**没有任何机制阻止第 9 条长出来**。
`crates/intel-db/Cargo.toml:32` 甚至把「不构成 Cargo 回路」当成依赖合法的理由——Cargo 只保证不成环，
不保证方向正确。F4 交付的是**可执行的约束**：一张分层表 + 一个检查器 + 一份违规登记表。

## 1. 交付物

| 文件 | 内容 | 对应验收 |
|---|---|---|
| `README.md`（本文） | 索引与判据总纲 | a1 |
| `01-layering-rules.md` | 允许的依赖方向、同层契约、**反例清单**（哪些 import 算违规） | a1 |
| `02-static-check.md` | 检查器设计、规则编号、接入构建流程、负控记录 | a2 |
| `03-violation-registry.md` | 现存违规逐条登记：本期修复 / 挂账+期限 | a3 |
| `04-history-retrieval.md` | 历史结论检索（沿用/推翻/无命中） | c-history |
| `05-plan.md` | **方案正文**：现状与边界、数据模型、契约、失败与回滚、取舍、给测试/研发的交接 | a1–a3 总纲 |
| `layers.json` | **唯一权威**分层数据（29 crate + 12 Python 模块 + 18 条同层契约） | a1/a2/a3 |
| `dependency-baseline.json` | 违规基线（现存 7 条挂账），CI 判定依据 | a2/a3 |
| `verify/f4_acceptance_probe.py` | 验收探针，`<a1\|a2\|a3\|c-history>` 各一条 | a1–a3 |
| `scripts/arch_dep_check.py` | 检查器本体（纯标准库） | a2 |

## 2. 判据总纲

沿用 F1 `04-dependency-graph.md` §4.0 的三条判据，**三条同时成立**才算分层违规：
①方向逆序 ②同质职责 ③可消除。F4 只把 ①（及可机器判定的归属/契约/地基派生）落到脚本，
②③ 由 `03-violation-registry.md` 的人判栏承担。这条分工必须写清，否则检查器绿了会被误读成
「架构没问题」。

机器判定矩阵（编号即检查器输出 code）：

| Code | 判什么 | 对应 ① |
|---|---|---|
| `R-LAYER-DIR` | `layer(依赖方) < layer(被依赖方)` | ①方向逆序 |
| `R-OWNER-DIR` | `owner=core` 依赖 `owner=domain` | ①+组织边界 |
| `R-SAMELAYER-UNSIGNED` | 同层边未登记 `sameLayerContract` | 契约缺失 |
| `R-FOUNDATION-IMPURE` | L0 依赖非 L0 | ①的特例（地板必须自持） |
| `R-BASELINE-NEW` | 出现基线外的违规 | 新增即失败 |
| `R-BASELINE-STALE` | 基线登记但已不违规 | 防基线变永久豁免 |
| `R-CONTRACT-STALE` | 契约登记但已无这条边 | 防契约漂移 |
| `R-UNKNOWN-CRATE` | 出现分层表外的包 | 未覆盖 = 无约束 |

## 3. 口径（三条不可放宽）

1. **`kind=dev` / `kind=build` 不参与分层违规判定**。F1 04 §2.2 已定：Cargo 允许 dev-dep 环，
   它是测试装配需要，不代表运行时依赖方向。全仓 8 条 dev 边全部登记在 `layers.json` 的
   `devEdges`（仅记录，不判）。`--strict-dev` 可临时打开用于评估。
2. **不许用「不成环」当合法理由**。这是 `intel-db/Cargo.toml:32` 的原话，也是 V-01 一直
   没被修的原因。方向正确性独立于无环性：L1 依赖 L2 即使无环也是错的。
3. **基线只收违规，不收全部依赖边**。基线膨胀成「所有边都在里面」时它就退化成快照，
   `R-BASELINE-NEW` 永远不会触发。检查器实现里显式按此语义分流（`apply_baseline`）。

## 4. 当前状态（2026-12-04）

```bash
$ python3 scripts/arch_dep_check.py
packages=29  crate-edges=112  py-edges=11  byKind={'normal': 115, 'dev': 8}  judged=115
same-layer=18  contract=18  baseline=7
rule-violations=7  carried=7  new=0  stale-baseline=0  stale-contract=0
已登记（挂账/本期修复，放行但必须可见）：
  [R-LAYER-DIR/挂账] intel-db -> document-router 期限 V-01 批次 A
  ...（共 7 条挂账）
OK  依赖方向检查通过：无新增违规、无基线漂移、同层边全部签约
$ echo $?
0
```

> G-01（`resource-engine -> tool-registry`）已在本卡下游提交 `4568eb54` 修掉并按四步收口，
> 所以基线从 8 条降到 7 条、`crate-edges` 从 113 降到 112。基线不是历史快照，
> 它必须等于**当前现存违规数**，否则 `R-BASELINE-STALE` 会红。

验收探针（每条验收条件一条子命令，退出码 0 = 成立）：

```bash
for t in a1 a2 a3 c-history; do
  python3 docs/architecture-3.0/audit-f4/verify/f4_acceptance_probe.py $t || echo "FAIL $t"
done
# 实测：四条全部 exit 0（a1 10 断言 / a2 22 断言 / a3 16 断言 / c-history 7 断言）
```

F1 认定 8 条违规（V-01 的 7 条 + **F1 漏掉的第 8 条 `resource-engine -> tool-registry`**，
F4 新增登记）；其中第 8 条已在本期修复，**现存 7 条全部挂账**到 V-01 批次 A/B1/B2。
逐条处置见 `03-violation-registry.md`。

> 探针不钉死条数：a2/a3 的判据是「违规数 == 基线条目数 == carried 且 new/stale 全 0」，
> 因此每修掉一条（基线 7→6→…）探针不需要跟着改，只有文档要同步数字。
