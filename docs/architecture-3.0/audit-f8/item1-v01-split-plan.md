# item1 — V-01 intel-db 反向依赖拆分方案

## 目标

消除 `intel-db` 对 7 个上层引擎（tool-engine / tool-registry / runtime-gateway /
document-router / report-engine / research-engine / verification-engine）的反向依赖，
把纯仓储/领域面（knowledge-store）与编排面（knowledge-orchestrator）分离，
使 `intel-db` 不再既是 L1 存储又是 L2/L3 编排。

## 反向依赖根因分解（磁盘实读定案）

| # | 泄漏点 | 文件 | 性质 | 处置 |
|---|--------|------|------|------|
| 1 | `tool_registry::jsonschema_lite::validate_instance` | `src/ir.rs:163` | 领域模型依赖 L2 | **jsonschema_lite 下沉 database** |
| 2 | `tool_registry::hash::sha256_hex` | `src/search_cache.rs:44` | 纯仓储依赖 L2 | ✅ 已修（commit 1a4f6ea0，改 database::hash） |
| 3 | `report_engine::validate_ir` | `src/report_repo.rs:58` + `src/maintenance.rs:97` | 纯仓储/审核依赖 report-engine | 见下方「validate_ir 重排」 |
| 4 | 编排面 4 文件 + 2 bin 依赖引擎 | parser/embed_worker/gov_worker/search + bin/rp-report/rp-manifest | 本职编排 | 拆分到 knowledge-orchestrator（第二阶段） |

## 第一阶段：消除校验器反向依赖（本方案先做）

### 决策：jsonschema_lite 下沉到 database

- `jsonschema_lite` 是「JSON Schema draft 2020-12 校验」通用能力，与 tool-registry
  的「工具清单校验」业务无关，放 tool-registry 是历史遗留（模块注释 :14 自认「改名属跨 crate
  重命名，留待后续」）。
- `database` 是深度 0 基础设施（已承载 `hash` 与 `sha256_hex`，已有 serde_json 依赖，
  vendor 已镜像 jsonschema/jsonschema-regex/jsonschema-value 三包）。
- 下沉后：`report-engine` 从「依赖 L2 tool-registry」降到「依赖 L0 database」；
  `intel-db` 的领域文件 `ir.rs` 不再依赖 tool-registry。

### 改动清单（行为保持，零语义变化）

1. `crates/database/Cargo.toml`：加 `jsonschema = { version = "0.56", default-features = false }`
2. `crates/database/src/jsonschema_lite.rs`：新建（从 tool-registry 复制 93 行门面 +
   5 条测试，文档注释改为通用表述，去掉「registry 内部用」措辞）
3. `crates/database/src/lib.rs`：加 `pub mod jsonschema_lite`
4. `crates/tool-registry/src/jsonschema_lite.rs`：改为 `pub use database::jsonschema_lite::*;`
   （保留模块路径出口，兼容 tool-engine/plugin-registry 既有 `tool_registry::jsonschema_lite::`
   引用，零改名）
5. `crates/tool-registry/Cargo.toml`：移除 `jsonschema` 直接依赖（下沉后不再直接使用）
6. `crates/report-engine/src/ir.rs:20` + `src/qc.rs:24`：`use tool_registry::jsonschema_lite;`
   → `use database::jsonschema_lite;`
7. `crates/report-engine/Cargo.toml`：移除 `tool-registry = { workspace = true }`（report-engine
   唯一依赖 tool-registry 的目的就是 jsonschema_lite）
8. `crates/intel-db/src/ir.rs:163`：`tool_registry::jsonschema_lite::validate_instance`
   → `database::jsonschema_lite::validate_instance`

### validate_ir 重排（本阶段一并处理）

`report_repo.rs:58` 与 `maintenance.rs:97` 调 `report_engine::validate_ir` 是「写前校验兜底」。
它反向依赖 report-engine，违反 report_repo.rs 头注释 :8-9 自述的分层纪律
（「本层只收 serde_json::Value，不引 report-engine 类型——避免 crate 反向依赖」）。

**处置**：report-engine 已下沉依赖到 database（本阶段第 6-7 步后，report-engine 仅依赖
database/domain/serde/serde_json + 渲染库，零 engine 依赖）。此时 intel-db → report-engine
的依赖方向仍是「L1 存储 → 渲染器」，仍是反向（渲染器在 L2）。

**裁决（行为保持优先）**：本阶段**不**移除 validate_ir 调用（写前校验是 fail-closed 兜底，
移除会改变行为）。改为**记录为第二阶段拆分项**：knowledge-store 拆出时，把
`report_engine::validate_ir` 的调用点从「纯仓储」移到「编排面」（bin/rp-report.rs 在写库前
先校验，store_report 只收已验证的 Value）。这是 knowledge-orchestrator 拆分的一部分，
本阶段只做 jsonschema_lite 下沉（消除 ir.rs 的 tool_registry 泄漏 + 让 report-engine 降依赖）。

## 验证（每步绿）

- `cargo build --offline -p database -p tool-registry -p report-engine -p intel-db`
- `cargo test --offline -p database -p tool-registry -p report-engine -p intel-db`
- `python3 scripts/arch_dep_check.py`（F4 检查器，确认无新增违规）

## 第二阶段（待排期）：knowledge-store / knowledge-orchestrator 拆分

按 F1 审计 04-dependency-graph.md 档 A：拆 `knowledge-store`（纯仓储：card_repo/document_repo/
report_repo/commit/object_store/run_pins/search_cache/ingestion/knowledge_graph/ir/maintenance，
只依赖 database/domain）+ `knowledge-orchestrator`（编排：parser/embed_worker/gov_worker/search/
run_manifest/candidate_semantic/batch_review/bench + 8 bin，依赖上层引擎）。
validate_ir 调用点随纯仓储→编排面的重排一并处理。
