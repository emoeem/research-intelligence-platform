# 04 · 三侧对外行为兼容（a4）

> 契约版本：1.0.0 · 验收条件 a4「三侧对外行为兼容」

## 一、结论

本期 F2~F6 改造**未改动 Rust Core / Python Worker / Web 前端任何对外行为**。三侧唯一的「代码级」改动是 F4 的 resource-engine 内部哈希实现替换，对外行为等价。三侧兼容清单如下。

## 二、Rust 侧（native_rust）

| 改动 | 性质 | 对外影响 |
|---|---|---|
| F2 新增 `crates/knowledge-contracts` | 纯契约 crate（无对外 API 消费者，仅被 F6 门禁引用） | 无 |
| F3 新增 `crates/registry-plane` | 注册面（未接线到既有 tool/plugin 注册路径，纯新增） | 无 |
| F4 改 `resource-engine/src/sqlite.rs` `sha256_hex` | 内部实现替换：`tool_registry::hash::sha256_hex(data)` → `sha2::Sha256::digest(data)` + hex 拼接 | **等价**：函数签名 `pub fn sha256_hex(data: &[u8]) -> String` 不变，字节结果一致，`cargo test -p resource-engine` 11/11 通过 |
| F5/F6 新增检查器/编排器脚本 | 纯 Python 标准库脚本，不进运行时 | 无 |

唯一「对外」可观察的 Rust 变化是 F4 让 `resource-engine` 不再 `pub` 暴露 `tool_registry` 依赖（删依赖项），但 `resource-engine` 本就不对外 re-export `tool_registry`，无消费者受影响（G-01 唯一引用点就是 sqlite.rs 内部那处）。

## 三、Python Worker 侧（python_worker）

本期**零改动** workers/python/ 任何文件。回归 256 tests OK（skipped=30，均为 stix2 缺失的环境性跳过），证明行为未变。

## 四、Web 前端侧（React）

本期**零改动** web/ 任何文件。typecheck 通过 + vitest 162/162，证明行为未变。

## 五、判据

三侧对外行为兼容 = 三侧零改动（Python/Web 绝对零改动；Rust 仅 1 处内部等价替换，已由签名不变 + 单测 11/11 证明）。无需要额外「兼容性测试」的对外契约变化，因为本期根本没有对外契约变化。
