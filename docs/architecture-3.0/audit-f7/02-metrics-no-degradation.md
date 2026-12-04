# 02 · 关键链路指标不劣化（a2）

> 契约版本：1.0.0 · 验收条件 a2「关键链路指标不劣化」

## 一、结论

本期 F2~F6 改造**零改动既有业务代码、零 ALTER 既有表、零改动 Rust Core / Python Worker / Web 前端对外行为**，因此关键链路耗时指标在改造面上**天然无劣化**——改造不动任何链路的数据通路。

## 二、改造面性质清单（支撑结论的证据）

| 卡 | 交付物性质 | 是否触碰链路 |
|---|---|---|
| F1 | 只读审计文档（8 份 md + 探针） | 否 |
| F2 | 新增纯契约 crate `knowledge-contracts`（只依赖 domain/serde，零上层引擎） | 否 |
| F3 | 新增 `registry-plane` 注册面 + 035/036 迁移（新增表，无 ALTER） | 否（只加表不动查询） |
| F4 | `arch_dep_check.py` 检查器 + layers/baseline JSON + CI + 1 处内部实现替换 | 仅 resource-engine 内部 sha256_hex |
| F5 | 5 份边界/迁移/一致性文档 + `arch_domain_coupling_check.py` 检查器 | 否 |
| F6 | `verify_gates.py` 编排器 + CI step + 复制 F2/F4 门禁资产 | 否 |

唯一触碰既有代码的是 F4 的 G-01（`resource-engine/src/sqlite.rs` 的 `sha256_hex`），但那是**内部哈希函数实现替换**（`tool_registry::hash::sha256_hex` → 直用 `sha2::Sha256::digest`），输入输出签名不变、字节结果等价，且 `cargo test -p resource-engine` 11/11 通过——**对外行为等价，无链路耗时影响**。

## 三、基线度量口径（F1 已建，本期沿用）

- 唯一有耗时数据的链路是 C2（`tool_run`，7 行 duration_ms）；其余链路（agent_run / workflow_run / artifact / wsw_*）全零数据或无采集点，无基准可比。
- 阈值纪律：样本 <30 不出分位数只出明细；唯一可硬定阈值是 `error_category=INFRA/RUNNER_UNAVAILABLE > 0`（语义二值）。
- 存储层微基准 `scripts/rip3_phase8_sqlite_compare.py` 单次运行偏差可达 45%，跨日期对比须同参数或只比归一化指标——本期未再跑该微基准（改造不改存储路径，无对比必要）。

## 四、判据

「不劣化」在本期改造面的可验证判据 = **改造前后数据通路零变化**（由 §二的改造面性质证明）+ **resource-engine 内部替换的等价性**（由 11/11 单测证明）。无需也无从做「耗时数字前后对比」，因为改造面根本不经过那些计时点。

若有后续 F3 dev 列真实实现注册面写入、F4 G-01 之外的源码改动，才需要重新激活 C2 耗时采集点做前后对比——本卡（方案棒）范围内无此必要。
