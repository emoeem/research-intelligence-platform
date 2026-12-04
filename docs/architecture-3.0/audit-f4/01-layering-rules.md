# 01 · 允许的依赖方向与反例清单

对应验收：**a1**「文档化允许的依赖方向（L4→L3→L2→L1、同层按契约依赖），并给出反例清单（哪些 import 属于违规）」

数据权威是 `layers.json`。本文解释它为什么长这样，以及**什么样的 import 会被判违规**。

## 0. 判据口径（沿用 F1 04 §4.0）

分层违规要**三条同时成立**才算：

| # | 判据 | 机器可判 | 本文承担 |
|---|---|---|---|
| ① | **方向逆序**：`layer(被依赖) > layer(依赖)` | ✅ 检查器 | 反例 1/2/3 |
| ② | **同质职责**：被依赖方在该边上的职责，可用依赖方自己层级的职责概括 | ❌ 人判 | 反例 1/2 |
| ③ | **可消除**：存在不引入新跨层边的重构使该边消失 | ❌ 人判 | 反例 1/2 |

只有 ① 成立时检查器会报，但**报出来不等于定性为违规**——② ③ 由人判补。
这条分工必须记住：检查器绿了不代表架构没问题，它只保证「没有新的方向逆序」。

**dev 边不参与判定**：`kind=dev` / `kind=build` 的依赖不计入分层违规（F1 04 §2.2 已定）。
Cargo 允许 dev-dep 环，它是测试装配需要，不代表运行时依赖方向。全仓 8 条 dev 边登记在
`layers.json.devEdges`（仅记录），`--strict-dev` 可临时打开评估。

---

## 1. 分层与方向

```
L4  Domain & Application   wsw-runtime wsw-message wsw-poc rtis-kit mcp-server rp-mcp-parity rp-eri-parity
          ↓ 只许向下
L3  Intelligence            agent-engine workflow-engine plugin-orchestrator
          ↓
L2  Capability Plane        tool-engine tool-registry plugin-registry plugin-runtime runtime-gateway
                            context-broker search-engine unified-search document-router
                            report-engine research-engine verification-engine
          ↓
L1  Knowledge Plane         intel-db quality-engine resource-engine audit-engine
          ↓
L0  Foundation              domain database rtis-search
```

**允许**：`L4 → L3 → L2 → L1 → L0`，以及任意跨层向下（`L4 → L1`、`L3 → L0` 都合法）。
**允许**：同层依赖，但**必须逐条写进 `layers.json.sameLayerContract`**，写明「为什么可以互相看见」。
**允许**：`L0 → L0`（地基之间），当前实测 3 个 L0 crate 零互依赖。
**禁止**：低层依赖高层、L0 依赖任何非 L0、`owner=core` 依赖 `owner=domain`。

### 为什么方向是向下而不是向上

下层是上层的能力提供者，上层是下层的使用者。反向依赖意味着「提供者需要知道使用者的存在」，
后果是**下层无法单独编译、单独测试、单独替换**——`intel-db`（L1 仓储）依赖 7 个 L2 引擎，
就是它既是仓储又是编排器的原因（F1 V-01），拆 knowledge-store 时会被这 7 条边卡住。

### owner 轴为什么单独管

`core`（通用内核）是给多条产品线复用的，`domain`（领域包）是某条产品线专用的。
`core → domain` 意味着**摘掉那条产品线时通用内核编译不过**。当前实测 0 条，但这条规则要
先立起来，因为 `rtis-kit` / `wsw-*` 四个 domain 包正在被越来越多 crate 看见。

---

## 2. 反例清单：哪些 import 属于违规

下面是**具体到代码行**的反例。每条都给「错在哪」和「正确写法」。

### 反例 1 · L1 仓储反向依赖 L2 工具引擎（现存 7 条，V-01）

```rust
// crates/intel-db/src/embed_worker.rs:19-23
use tool_engine::adapter::{...};
use tool_engine::Engine;
use tool_registry::{Options, Registry};
```

`intel-db` 是 L1（Knowledge Plane，知识仓储），`tool-engine` / `tool-registry` 是 L2。
仓储为了「派发一次嵌入」而依赖整个工具执行引擎，等于让存储层知道执行层。

**错在哪**：`layer(1) < layer(2)`。Cargo 不成环（`tool-engine` 不依赖 `intel-db`）**不构成理由**。

**正确写法**：注入 trait。
```rust
// intel-db 侧只声明能力接口，实现由 L2/L3 侧在装配时传入
pub trait EmbeddingDispatch {
    fn dispatch(&self, plan: &EmbedPlan) -> Result<RunId, DispatchError>;
}
```
`knowledge-orchestrator`（新 crate，L3）实现它并持有 `tool-engine`；
`intel-db` 只拿 `&dyn EmbeddingDispatch`。这正是 F1 04 §3.4 档 A 的拆法。

### 反例 2 · L1 为一个哈希函数依赖 L2（现存 1 条，F4 新登记）

```rust
// crates/resource-engine/src/sqlite.rs:376-378
fn sha256_hex(data: &[u8]) -> String {
    tool_registry::hash::sha256_hex(data)
}
```

`resource-engine` 是 L1，`tool-registry` 是 L2。为了**一个 5 行的纯函数**引入整个 L2 crate，
是「可消除」的教科书案例（判据 ③）。

**错在哪**：`layer(1) < layer(2)`，且边上有且仅有一个纯函数调用点。

**正确写法**（二选一，优先 A）：
```toml
# A. 直接用 sha2（vendor 已有 0.10.9，database/intel-db/research-engine 均已直用）
sha2 = "0.10"
```
```rust
// A. 就地实现，5 行，与 tool_registry::hash 同口径（小写 hex）
fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(data);
    format!("{:x}", hasher.finalize())
}
```

```rust
// B. 下沉到 L0（统一口径，但要动 60+ 处引用，不建议在本期做）
// crates/domain/src/hash.rs → domain::hash::sha256_hex
```

> **不要**选「把 `sha256_hex` 下沉到 `domain`」当成顺手的事：全仓 60+ 处
> `tool_registry::hash::sha256_hex` 分散在 5 个 crate，一次改动会把 F4 变成重构卡。

### 反例 3 · L4 逻辑下沉成 L2 的通用库（当前 0 条，防护用）

```rust
// 假设出现：crates/tool-engine/src/xxx.rs
use wsw_message::Envelope;      // ✗ L2 依赖 L4 领域包
```

`wsw-message` 是 L4 领域包（WSW 产品线专用）。`tool-engine` 一旦依赖它，工具引擎就绑死了
WSW 产品线。**正确写法**：`tool-engine` 定义自己的 `Envelope` 视图，由 L4 侧做转换。

### 反例 4 · 同层「顺手复用」（现存 18 条里必须签约的那些）

```rust
// crates/context-broker/src/assemble.rs
use search_engine::Index;        // 同层 L2：合法，但必须签约
```

同层不是禁止，是**必须说明**。`context-broker` 要召回就得看索引，这成立；
`plugin-registry` 要校验插件声明的工具就得看 `tool-registry`，这也成立。
但如果哪天 `search-engine` 反过来 `use context_broker::...`，那就是双向耦合，
即使两条都「同层合法」也必须拆。

**判据**：同层边必须是**单向**的，且契约里能写出一句「前者需要后者的什么」。
写不出这句的，就是顺手复用，要拆。

### 反例 5 · 为了测试绕过方向（dev-dep 例外，但别滥用）

```toml
# crates/tool-engine/Cargo.toml:21-24 —— 合法，dev 边不判
[dev-dependencies]
runtime-gateway = { workspace = true }
```

Cargo 允许 dev-dep 环，`tool-engine` 的开发测试要经 `Gateway::dispatch` 而不是直调 Adapter
（P3-3 端到端要求），所以这条 dev 边是**必要的**。全仓 8 条 dev 边都登记在
`layers.json.devEdges`，检查器默认不判。

**但**：`[dev-dependencies]` 不能用来放「生产代码其实也想用的东西」。
判据——如果 `src/` 里有任何文件 `use` 了它，那它必须挪进 `[dependencies]` 并接受方向判定。
当前实测 0 条越界。

### 反例 6 · Python worker 侧

```python
# workers/python/catalog_worker.py:40 —— 合法（同层 L2，已签约）
from parsing_worker import _link_scheme, extract_frontmatter, extract_markdown_links
```

```python
# 假设出现：workers/python/embedding_worker.py（L1）
from catalog_worker import ...    # ✗ L1 依赖 L2
```

Python worker 之间只允许经 `worker_runtime`（L0 基座）和同层契约通信。
当前 11 条 py 边里 10 条指向 `worker_runtime`，1 条是同层契约 `catalog → parsing`。

### 反例 7 · 用 `path` 直写规避 `[workspace.dependencies]`

```toml
# crates/intel-db/Cargo.toml:34 —— 改写法不改变方向
report-engine = { path = "../report-engine" }
```

29 个 crate 里只有 16 个在 `[workspace.dependencies]` 里声明，其余用 `path` 直写。
**直写不受额外约束**：检查器解析 `path` 并解析到成员目录，一样判违规。
想靠换写法躲检查是躲不掉的，这条要写下来免得有人试。

---

## 3. 「同层按契约依赖」的契约要求

`layers.json.sameLayerContract` 每条必须给全四项：

| 字段 | 要求 |
|---|---|
| `edge` | `"src -> dst"`，必须与实测边逐字一致 |
| `layer` | 必须等于两端实际层（写错会被 `R-CONTRACT-STALE` 或人工评审挑出） |
| `reason` | **必须写出「前者需要后者的什么」**，不能写「历史原因」「先例」 |
| `since` | 可选，引入该边的时间/批次 |

契约是**双向义务**：删了契约但代码还在 → `R-SAMELAYER-UNSIGNED` 失败；
代码删了但契约还在 → `R-CONTRACT-STALE` 失败。两边都不许单独动。

---

## 4. 本期不做的事（明确边界）

- **不做** 跨进程/跨语言的依赖分析（`apps/server/rp_server.py` 与 Rust 侧的 HTTP 契约不在本卡）。
- **不做** 循环依赖检测（F1 已用 Tarjan 验证 0 个 cargo 真环）。
- **不做** 运行时依赖（动态派发、trait object 的实际装配）——静态 import 图看不到它，
  由 F5 的 L2 契约卡负责。
- **不重构** V-01/V-04/V-06/V-07/V-08/V-09/V-10，只登记 + 定处置（见 `03`）。
