# ADR-001：命名规范与模块化仓库边界

- 状态：已采纳（2026-12-05）
- 决策者：项目 owner
- 取代：无（此前无任何命名规范文档，靠口头约定）

## 背景

项目在 2026-12-04 完成架构 3.0 的七卡改造后，命名在七个层面上出现了五种写法：

| 层面 | 现状（改造前） |
| --- | --- |
| GitHub 仓库 | `research-intelligence-platform` |
| 本地目录 | `research-platform` |
| 产品名（README） | `RIP：Research Intelligence Platform` |
| Rust crate 前缀 | 25 个裸名（`domain`/`tool-engine`）+ 6 个域前缀（`rtis-`/`wsw-`/`plugin-`） |
| 二进制前缀 | `rp-`（28 个）、`rtis-`（6 个）、`rip-`（1 个） |
| Manifest id 命名空间 | `rip.<域>.<名>`（13 个域） |
| Studio 项目 / 服务 | 项目 `research-platform`，服务 `rip-monorepo` |

owner 的诉求（逐字）：

> 「我因为要模块化，所以项目的仓库的名字和对应的平台需要区别开啊，这样才方便对每一个项目分别进行管理」

问题不是「名字不够漂亮」，而是**同一个东西在不同层面有不同名字，导致无法按模块分别管理**：
- `rp-`（research **p**latform）与 `rip`（**R**esearch **I**ntelligence **P**latform）是同一个产品的两套缩写，没有任何规则说明何时用哪个；
- 仓库名 `research-intelligence-platform` 与目录名 `research-platform` 不一致，clone 下来的目录名对不上任何文档；
- Studio 里项目叫 `research-platform`、服务叫 `rip-monorepo`、仓库叫 `research-intelligence-platform`，三处都不同。

## 决策

### 1. 三层命名，各管一件事

| 层 | 命名式 | 作用 | 唯一性 |
| --- | --- | --- | --- |
| **产品族** | `rip` | 品牌与 manifest 命名空间 | 全局唯一 |
| **代码仓库** | `rip-<角色>` | 一个可独立发布/独立 CI 的代码单元 | 每个仓库唯一 |
| **平台实例** | `rip-platform-<环境>` | 一个部署运行体（Studio 项目 / 服务） | 每个实例唯一 |

`rp` 作为缩写**正式废止**，只在历史二进制名与历史文档中作为遗留存在，不再用于新命名。

### 2. 仓库边界 = 架构层边界，不按 crate 拆

拆库的单位是**架构层 + 发布节奏**，不是单个 crate：

| 仓库 | 内容 | 拆出条件 |
| --- | --- | --- |
| `rip-core` | L0–L3 全部 core crate（27 个）+ apps + web + workers(core) | —（本体） |
| `rip-pack-security` | L4 的 5 个 domain crate + 6 个 domain 模块 | 当 Security Pack 需要独立发版节奏时 |
| `rip-pack-development` | 未来的开发域包 | 当出现第一个真实交付物时 |

**当前不拆**：`arch_dep_check.py` 已证明 core 对 domain 零反向依赖（`rule-violations=0`），拆库在技术上已就绪，但没有独立发版需求时拆库只会增加 CI 与版本对齐成本。本 ADR 只**锁定命名与边界定义**，不触发实际拆分。

### 3. crate 与二进制命名规则

**crate 名**：core 用裸名（`tool-engine`），domain 必须带域前缀（`rtis-*` / `wsw-*`）。
判据：`layers.json` 的 `owner` 字段 —— `core` 裸名，`domain` 带前缀。

**二进制名**：
- core crate 产的 bin 一律 `rp-*`
- domain crate 产的 bin 一律 `<域前缀>-*`（`rtis-kit` → `rtis-*`，`wsw-*` → `wsw-*`）
- 唯一豁免：`rtis-kit` 的 `rt`（历史命令名，被 `apps/server/selftest_rt4.sh`、`crates/agent-engine/src/bin/rp-agent.rs`、`crates/context-broker/src/sources/rtis.rs` 等 6 处硬引用，改名需同步外部脚本，收益不抵风险）

**manifest id**：`rip.<域>.<条目>`，域从下列封闭集合取：
`archive` `crack` `doc` `kb` `knowledge` `media` `net` `ops` `recon` `security` `text` `web` `wsw`

新增域需在本 ADR 追加一行并说明「为什么现有 13 个域装不下」。

### 4. 机器判据

`scripts/naming_check.py` 把上述规则变成可执行断言，退出码 0 = 合规 / 1 = 有违规。
纳入 `scripts/verify_gates.py` 作为**门禁④**（与原三门禁并列，不混入契约门语义）。

## 后果

**正面**：
- 任何人新增 crate / bin / manifest 时，命名对错可被 CI 判定，不靠记忆；
- 仓库名、目录名、平台名一致，clone 下来不用猜目录叫什么；
- 拆库边界已定义，Security Pack 要独立发版时直接照表执行。

**负面 / 代价**：
- 已有 `rp-*` 二进制（28 个）不重命名 —— 它们被 `manifests/`、`scripts/`、systemd unit、文档广泛引用，重命名是纯机械但高风险的改动，收益仅是美观。规范只约束**新增**命名，历史遗留登记在案。
- `rip-semgrep-guard`（core crate 里的 `rip-` 前缀 bin）是唯一真实违规，本次修正为 `rp-semgrep-guard`。

## 落地清单

1. 本 ADR 入库
2. `scripts/naming_check.py` + 纳入 `verify_gates.py`
3. 修 `rip-semgrep-guard` → `rp-semgrep-guard`（含 manifest `binary` 与 `binary_sha256` 重算）
4. GitHub 仓库改名 `research-intelligence-platform` → `rip-core`，本地目录 `research-platform` → `rip-core`
5. Studio 项目 / 服务名对齐（`research-platform` → `rip-core`，`rip-monorepo` → `rip-core`）
