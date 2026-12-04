# F5-a4 · 适配层移除计划 + 机器验证完成判定

> 本稿为 REQ-2026-001-05（F5）的 a4 交付物。
> 两部分：①适配层（Python worker / Node mjs）的移除计划；②机器验证（静态检查器 `arch_domain_coupling_check.py`）的完成判定。

---

## 1. 适配层移除计划（V-06 的降级适配层到期删除）

a1 裁决：V-06 四套实现保留 Rust 一套（`rt` CLI + rtis-search + rtis-kit），Python worker 与 Node mjs 降级为兼容适配层，到期删除。

| 适配层 | 当前形态 | 降级动作 | 移除版本 | 移除前置条件 |
|---|---|---|---|---|
| `workers/python/rtis_kb_worker.py` | 独立实现检索 | 改为转发到 Rust `rt`（薄封装，只做 worker 协议 ↔ CLI 转换） | v1.(x+1).0 | Rust `rt` 覆盖其全部导出能力（`search/get/stats`）且 a3 检索一致 |
| `integrations/rtis/rtis_kb.mjs` | Node 引擎 | 改为转发到 Rust `rt`（MCP 层薄封装） | v1.(x+1).0 | 同上 |
| `scripts/rip_kb_search.py`（V-09） | Python 检索脚本 | 改为 `rt` 的别名包装 | v1.(x+1).0 | 同上 |

> **不删的**：`workers/python/stix_decoder_worker.py` / `stix_interop_worker.py` / `tls_inspect_worker.py` / `extension_audit_worker.py` 是 domain 内**真实能力**（非 RTIS 检索的四套重复实现），不属于 V-06 降级对象，保留在 domain。

### 1.1 移除四步（每个适配层）

1. **能力对齐**：列出适配层所有导出能力，逐一映射到 Rust `rt` 的等价命令，生成对齐表。
2. **转发改造**：适配层内部逻辑替换为 `rt` 调用（不做业务判断）。
3. **a3 验证**：对 §3 固定夹具跑双跑对比，差异归零/评审达标。
4. **到期删除**：下一个版本发布时删除适配层文件，`domain-ports` 契约 + `rt` 二进制成为唯一入口。

---

## 2. 机器验证完成判定（静态检查器）

新增 `scripts/arch_domain_coupling_check.py`（纯标准库，与 F4 的 `arch_dep_check.py` 同风格），**专查「core 源码里硬编码的 domain 字面量」**——这是 F4 cargo 检查器的盲区。

### 2.1 检查规则（5 条挂账基线，对应 C-1~C-5）

| 规则码 | 检查内容 | 挂账位置（迁移后应为 0 命中） |
|---|---|---|
| DC-C1 | `crates/context-broker/src/sources/rtis.rs` 出现 `poc search`/`poc get` 协议字面量 或 默认 `integrations/rtis` 路径 | S3 完成后消除 |
| DC-C2 | `crates/verification-engine/src/provider.rs` 出现 `integrations/rtis/rt.py` 或 `python3` 载体 | S4 完成后消除 |
| DC-C3 | `crates/search-engine/src/index.rs` 出现 `FROM poc`/`k_meta` 私有表名 SQL | S2 完成后消除 |
| DC-C4 | `crates/agent-engine/src/bin/rp-agent.rs` 出现默认 `integrations/rtis` 路径 | S5 完成后消除 |
| DC-C5 | `crates/intel-db/src/batch_review.rs` 出现 `curation/k_meta_overlay.json` 写路径 | S1 完成后消除 |

### 2.2 判定逻辑（与 F4 一致的三态退出码）

| 退出码 | 含义 |
|---|---|
| 0 | 通过：5 条规则全部 0 命中（core 已完全解耦 domain 私有面） |
| 1 | 判定失败：存在命中（迁移未完成） |
| 2 | 数据缺失：检查器自身报错（非业务判定） |

### 2.3 完成判定（a4 验收锚）

**a4 通过 = `arch_domain_coupling_check.py` 退出码 0**，即 5 条挂账规则全部归零。

这与 a2 §5 的「a4 静态检查归零」一致。检查器带 `--json` 输出每条规则的命中 file:line，便于定位。

---

## 3. 给下一棒

- 检查器 `arch_domain_coupling_check.py` 是 a4 的机器产物，与本文档一并交付。
- 它以 5 处耦合为**挂账基线**：当前（未迁移）退出码应为 1（命中 5 处），S1~S5 每完成一步命中减 1，全部完成后退出码 0。
- 挂账基线在 `docs/architecture-3.0/audit-f5/coupling-baseline.json`（version 1，5 条 DC-C1~DC-C5，各带 rule/location/pattern/owner/disposition）。
- 负控：检查器必须能被「注入一个 domain 字面量」点亮（新增一条命中 → 退出码 1），否则检查器没有辨别力，不构成有效验收。
