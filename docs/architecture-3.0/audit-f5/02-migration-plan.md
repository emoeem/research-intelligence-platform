# F5-a2 · 迁移方案（过渡适配层 + 双跑开关 + 切换条件 + 版本周期）

> 本稿为 REQ-2026-001-05（F5）的 a2 交付物。
> 前提：a1 已划定 5 个 domain crate + 6 个 domain worker + 5 处源码级耦合（C-1~C-5）。
> 本稿不写代码，只定「适配层在哪、双跑怎么开、什么条件能切、一个周期上限多久」。

---

## 1. 迁移原则

1. **transport 先行，schema 后行**：先让 core 与 domain 之间只剩「中性接口 + 环境变量」，再逐步收 schema 字面量。
2. **每步可独立验证**：每一步都有一条「迁前→迁后」的对比命令，差异为零才进入下一步（见 a3）。
3. **双跑有期限**：一个版本周期，到期强制收敛或重新评审，不长期挂账（这是 F1 风险表「双跑成本」的硬约束）。
4. **core 永不写 domain 目录**：C-5 是最先修的一条，因为它不是「读取」而是「写入」，反向数据流危害最大。

---

## 2. 适配层位置与形态

**一个适配层，两个落点**：

| 落点 | 位置 | 职责 |
|---|---|---|
| 适配层 A（source adapter） | `crates/context-broker/src/sources/`（保留现有 `rtis.rs`，只改内部） | 把「红队知识检索」抽象为 `ExternalKnowledgeSource` 契约，`RtisSource` 变成该契约的一个实现 |
| 适配层 B（provider adapter） | `crates/verification-engine/src/provider.rs`（保留现有 `RtisPocProvider`，只改路径与载体） | 把「POC 引用面」抽象为 `PocReferenceProvider` 契约，`RtisPocProvider` 变成实现 |

**新增一个契约 crate（domain 侧导出面）**：

```
crates/knowledge-contracts/           # F2 已建，L1 契约
crates/domain-ports/                  # 本卡新增：domain 对外公开契约（中性导出面）
  ├── src/lib.rs
  ├── src/search_export.rs            # ExternalKnowledgeSource / SearchExport 契约
  └── src/poc_reference.rs            # PocReferenceProvider 契约
```

> `domain-ports` 是 **core 与 domain 之间的唯一契约层**，方向与 F2 一致：core 只依赖 `domain-ports` 的 trait，domain 提供实现，谁都不直接依赖对方的源码。
> 命名沿用 F2 的 `knowledge-contracts` 模式（trait + `VERSION` + `CONTRACT` 常量 + `include_str!` 文档即代码）。

---

## 3. 双跑开关

双跑开关用**环境变量**承载，不进代码分支硬编码，运行时注入：

| 开关 | 取值 | 语义 |
|---|---|---|
| `RIP_RTIS_DIR` | 目录路径 / 空 | 空 = domain 未安装 = core 不激活 `RtisSource`（缺省不指向 `integrations/rtis`） |
| `RIP_DOMAIN_EXPORT` | 中性索引文件路径 / 空 | 空 = core 直读旧 schema（回退）；非空 = core 读 domain 导出的中性索引（新路径） |
| `RIP_DUAL_RUN` | `on` / `off` | `on` = 新旧两路都跑并比对差异（a3 的对比命令入口）；`off` = 只跑新路径 |
| `RP_RTIS_DB` | 路径 | 已有变量，保持兼容，缺省改由 `RIP_RTIS_DIR` 派生 |

**开关生命周期**：

```
RIP_DUAL_RUN=on  ──→  双跑期（一个版本周期）  ──→  差异归零 + 评审通过  ──→  RIP_DUAL_RUN=off（切新路径）
                                                     │
                                                     └── 差异不为零 → 不切换，挂账并重新评审
```

---

## 4. 迁移顺序（五步，按危害倒序）

| 步 | 目标耦合 | 动作 | 迁移后 core 里不再出现 |
|---|---|---|---|
| S1 | C-5（intel-db 写 domain 目录） | `write_rtis_overlay_atomic` 迁到 rtis-kit；core 改为读 `RIP_DOMAIN_EXPORT` 指向的 overlay 产物 | `curation/k_meta_overlay.json` 写路径 |
| S2 | C-3（search-engine 直读 poc/k_meta 表） | domain 新增 `rt poc export-index`，产出中性索引；core `load_rtis_candidate_weapons` 改读中性索引 | `poc`/`k_meta` 表名 + 私有 SQL |
| S3 | C-1（context-broker RtisSource 协议字面量） | 协议抽象为 `ExternalKnowledgeSource` 契约；载体已是 Rust `rt`，不改载体，只把 `poc search/get` 收敛为契约方法 | `poc search`/`poc get` 字面量 |
| S4 | C-2（verification-engine rt.py 路径+Python 载体） | `rt.py` → `rt` 二进制（跟随 C-1 统一载体）；`python3` → 直接 spawn `rt`；路径改 `RIP_RTIS_DIR` | `integrations/rtis/rt.py`、`python3` |
| S5 | C-4（agent-engine 装配默认路径） | 随 S3，装配点改读环境变量，缺省不激活 | `integrations/rtis` 默认路径 |

> 顺序理由：S1/S2 是「写/读 domain 私有数据」，危害最高先修；S3/S4 是「子进程 Adapter」，已经是 transport 解耦，只是路径/协议字面量；S5 是 S3 的自然连带。

---

## 5. 切换条件（硬门槛）

切换（`RIP_DUAL_RUN=off`）必须**同时**满足：

1. **a3 差异归零**：对同一输入集合，新旧路径输出逐字节一致（或差异清单经评审接受，接受项逐条登记理由）。
2. **a4 静态检查归零**：`arch_domain_coupling_check.py` 报出的挂账耦合从 5 处降为 0 处。
3. **core 回归通过**：`cargo test --offline --workspace`（或至少 core 闭包）无新增失败。
4. **评审通过**：架构负责人 `studio_task_design status=approved`（非作者）。

任一不满足，保持 `RIP_DUAL_RUN=on`，挂账并重新评审。

---

## 6. 一个版本周期上限

| 项 | 值 | 说明 |
|---|---|---|
| 版本周期 | **1 个 release 版本（v1.x.0 → v1.(x+1).0）** | 即双跑从「本版本发布」开始，到「下一版本发布」结束 |
| 硬上限 | **2 个 release 版本** | 超过 2 个版本仍未收敛，强制暂停双跑，回到单路径（旧或新，由架构负责人裁决），并重新评审迁移方案 |
| 到期动作 | 到期未切换 → `RIP_DUAL_RUN` 强制 `off` + 挂账 + 重新评审 | 防止「长期挂账」 |

> 版本周期以 `knowledge-contracts` 的 `CONTRACT_PLANE_VERSION` 与 domain-ports 的 `DOMAIN_PORTS_VERSION` 为锚，语义版本（semver）递增一次即一个周期。

---

## 7. 给下一棒

- 本稿是**方案**，不是实现。实现（S1~S5 的代码改动）由 dev 棒在 F5 的 dev 列完成。
- a4 的静态检查器会以本稿 §4 的五步为**验收锚**：S1~S5 每完成一步，检查器挂账数减 1。
- 双跑对比命令与差异判据见 `03-dual-run-consistency.md`（a3）。
- 适配层移除计划见 `04-adapter-removal-plan.md`（a5）。
