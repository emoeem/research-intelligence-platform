# 04 · 历史结论检索（命中 / 沿用 / 推翻）

对应验收：**c-history**「已检索历史结论（命中写清沿用/推翻，没命中写『已检索，无命中』）」

**检索条件**（可复跑）：
```bash
grep -rln "依赖方向\|分层违规\|L1 Knowledge\|L2 Capability" --include=*.md docs/
grep -rn "依赖方向" --include=*.md docs/
find docs -name "*.md" | wc -l          # 命中范围
```
检索范围：`docs/` 全量 Markdown + `legacy/architecture-2.0/` + `docs/rip3/decisions/`。
Git HEAD：`2ab9003c`（与 F1 基线一致）。

命中 **9 篇**与「依赖方向」直接相关，按处置分三类。

---

## 1. 沿用（4 篇）

### 1.1 `legacy/architecture-2.0/MODULE_BOUNDARIES.md` §8.2 五条依赖规则

```text
1. domain 被所有人依赖，不依赖任何人。
2. database 只被各 engine 依赖；engine 之间不互读库，只走接口或事件。
3. search-engine 可重建：删掉整个索引库，从 domain 库重灌即恢复。
4. audit-engine 是旁路：任何模块故障不得因审计写入失败而失败。
5. integrations 不得反向调用 engine 内部函数，只消费公开接口。
```

**沿用**：第 1 条 → `layers.json` 里 `domain` / `database` / `rtis-search` 定 L0 且实测零出边，
`R-FOUNDATION-IMPURE` 就是它的机器化。第 2 条的前半（engine 之间不互读库）→ 同层契约要写
「经公开接口」，不是「互读表」。第 5 条 → 现在由 `owner=core/domain` 轴承担（`R-OWNER-DIR`）。

**未沿用**：第 2 条后半「只走接口或事件」在 Rust 里没有强制手段（trait object 装配静态不可见），
所以 F4 只能判声明层。这一点必须明说，见 `02-static-check.md` §8 局限 2。

### 1.2 `docs/RIP-2.0-PLATFORM-AND-TOOLING-PLAN.md:728`

> 每个新 Crate 必须有清晰职责、公开接口、错误类型、测试和**依赖方向**。不要建立巨型 platform Crate。

**沿用**为 `R-UNKNOWN-CRATE` 的依据：新 crate 不进 `layers.json` 直接失败——「有依赖方向」
从一句话要求变成机器可查的准入条件。这条今天就有反例价值：29 个 crate 里
`wsw-runtime` 18,072 行 5 子域（F1 V-04），正是「巨型 crate」那句话没落地。

### 1.3 `docs/rip3/decisions/ADR-0002` §二「依赖台账纪律（等号钉版 + lock 增量记录）」

> 新增 workspace 依赖一律 `=x.y.z` 等号钉 + lock 增量记录进 ADR 台账（承接 ADR-0002 纪律）。

**沿用其「台账」精神，但升级形态**：ADR 台账是人工维护的批次级记录，`layers.json` 是
机器校验的 crate 级记录。两者不冲突——ADR 记**第三方库**引入，`layers.json` 记**内部 crate**
方向。grep 确认历史上**没有任何**机器检查依赖方向的脚本（`scripts/` 24 个脚本，零命中
`layer_check` / `dep_direction` / `arch_check`），本卡是第一次。

### 1.4 `docs/rip3/wsw/WSW-2-ADR.md:49`

> **依赖方向**：`scope ← handler ← listener`；`authority ← listener`；`persist ← handler`；
> 全部可消费 `wsw-message`。

**沿用**为「crate 内部模块级方向」的既有先例。F4 判 crate 间，不判 crate 内——但这条证明
「写下方向」是本仓既有习惯，只是从来没有执行机制。

---

## 2. 推翻（3 篇，口径纠正）

### 2.1 `crates/intel-db/Cargo.toml:32`（代码注释，非文档）

> research-engine 只依赖 domain/serde/jsonschema/sha2，不依赖任何存储 crate，
> 故 intel-db → research-engine 不构成回路（Cargo 已验）。

**推翻**。无环 ≠ 方向正确。Cargo 保证的是「不成环」，不是「L1 不依赖 L2」。
这条注释是 V-01 八年不修的语言学原因——它给出了一个听起来成立的免责。

### 2.2 `docs/phase9/PHASE9-DESIGN.md` §四「CLI 面与依赖方向的裁定」

> rp-tool 所在 crate（tool-registry）不能反向依赖 tool-engine（tool-engine 依赖 tool-registry，**cargo 禁环**）……

**结论沿用，理由推翻**。当时把「cargo 禁环」当成禁止反向依赖的依据——这恰好是反的：
Cargo 只禁环，不禁方向。如果哪天 `tool-engine` 不再依赖 `tool-registry`，这条反向依赖
会被 Cargo 放行，但架构上依然是错的（tool-registry 是 L2 更底层的能力面）。
正确的理由应该是「tool-registry 是 L2 被依赖最多的 crate（#rev=15），反向会形成扩散」。
当时的**技术选择**（rp-tool 三执行子命令走最小 MCP 客户端）是对的，且今天仍在用。

### 2.3 `docs/phase0/CONTEXT-BROKER-DESIGN.md:363-366`

> 依赖：`domain`、`database`、`audit-engine`、`search-engine`（知识检索；**先例**：search-engine
> 已依赖 resource-engine，engine 间公开接口依赖有实测先例，架构盘点:41）。

**推翻「先例即合法」这个论证方式**。`search-engine → resource-engine` 是 L2→L1 正向，
用它给 `context-broker → search-engine`（L2→L2 同层）做类比，前提就错了。
结果是：这条边今天合法，但合法理由是「context-broker 要召回就得看索引」（同层契约
`reason` 字段写的就是这句），不是「有先例」。

**这个论证方式在仓里有传染性**——`resource-engine/Cargo.toml:16-17` 的注释
「context-broker cache/assemble 同款先例」，用的也是同一套逻辑，而那正是 G-01 违规。
**F4 的契约必须写「前者需要后者的什么」，不接受「先例」**（`01-layering-rules.md` §3）。

---

## 3. 已过期但不作废（2 篇，只留方法论）

| 文档 | 过期内容 | 保留什么 |
|---|---|---|
| `docs/phase0/CURRENT-ARCHITECTURE-INVENTORY.md:41` | 「六 crate 依赖方向」（domain 零依赖 / database 仅 rusqlite / audit-engine 依赖 database+domain / resource-engine 依赖 database+domain / search-engine 依赖 database+domain+resource-engine / quality-engine 依赖 database+domain+serde）——**现在是 29 个 crate** | **方法**：去读各 crate 的 `Cargo.toml [dependencies]` 原文，不猜。F1 与 F4 都照这个做的。 |
| `docs/phase6/PHASE6-PLAN.md:131` 与偏差登记 5 | 「plugin-runtime 增 resource-engine 直连边……登记于本台账」；「运行期 plugin-runtime 不依赖 quality-engine（依赖方向约束按批次要求保持）」 | **惯例**：批次引入新边必须在批次文档登记。`layers.json` 把这条惯例变成可执行契约——`R-SAMELAYER-UNSIGNED` 就是「没登记就失败」。 |

**实证这批惯例的有效性**：`crates/plugin-runtime/Cargo.toml` 至今保留着那两段注释
（「依赖方向（本批约束：仅向 domain、database、audit-engine、plugin-registry，不反向）」
与「P6-6：…新增 tool-registry 直连边（本批次的四依赖约束为其批次内口径；本扩展随 P6-6
批次声明）」），且这些扩展**全部是正向或同层已签约边**——说明人工登记惯例在
plugin-runtime 这一个 crate 上是起作用的。失效的是跨批次、跨 crate 的积累
（`intel-db` 7 条依赖没有任何一条有登记理由）。

---

## 4. 明确无命中的检索项

| 检索项 | 结果 |
|---|---|
| 机器可执行的依赖方向检查（脚本/lint/build hook） | **已检索，无命中**。`scripts/` 24 个脚本、`.github/workflows/ci.yml` 8 个 job，均无分层检查 |
| 违规基线（baseline）概念 | **已检索，无命中**。历史只有「批次台账」人工记录，无「基线只减不增」机制 |
| 同层依赖契约清单 | **已检索，无命中**。17 条同层边全仓无任何一处集中登记 |
| `resource-engine -> tool-registry` 的引入登记 | **已检索，无命中**。`resource-engine/Cargo.toml:16-17` 只有「同款先例」注释，PHASE6/PHASE7 批次文档均无该边记录 → 印证它是**未登记的漂移**，F1 漏检也缘于此 |
| 违反分层的历史事故复盘 | **已检索，无命中**。无「因为这个依赖方向错了导致 XX」的记录，所以 F4 只能给结构性论证，不能给事故证据 |

---

## 5. 结论

1. **方向上从没缺过共识**（MODULE_BOUNDARIES §8.2 五条 + 计划:728 + 各 ADR），
   **缺的是执行**。这是 F4 存在的全部理由。
2. 三处「先例/无环即合法」的论证是 V-01 与 G-01 长期存在的直接原因，F4 已在文档层面
   推翻，并在契约字段上强制「写清前者需要后者的什么」。
3. 人工批次台账在单 crate 内有效（plugin-runtime 是正面例子），跨 crate 积累时失效
   （intel-db 是反面例子）。机器基线是补这个失效面的最小手段。
