# 资产扩充批 2（2026-11-30）：CVE List V5 + ATT&CK STIX + PayloadsAllTheThings 接入

承接批 0/1（cac2b991）的覆盖缺口审计结论，本批按"每源独立子批"管线接入
三个知识源（SecLists 资源面另批）。全部条目落 DISCOVERED，人工审核前不进
默认检索 lane（准入双闸：APPROVED + 插件可见）。

## 管线机制改动

- `crates/plugin-runtime/src/ingest.rs`：新 parser 两个（catalog_entry 复用，
  零 SQLite schema 迁移）：
  - `cvelist_v5_json`：CVE Record 5.x 合并包，item_key=cveId（复用
    is_cve_identifier），官方英文描述进 description，affected/references 进
    meta/body；dataVersion 非 5.x、count 漂移、duplicate、cveId 非法全部
    结构化拒绝；CVSS/PoC 状态显式 not assessed；1 GiB 硬帽（2025+2026 双年
    窗口实测 587 MiB）。
  - `attack_stix_json`：STIX bundle attack-pattern 按 mitre-attack
    external_id（Txxxx[.xxx] 校验）建条目；revoked/deprecated 排除；
    kill chain 阶段/平台/has_detection 保留原值；空技术面/非 bundle 拒绝；
    256 MiB 硬帽。
  - KIND_PARSER 双处（ingest.rs + plugin-registry/validate.rs）6→8；
    `schemas/plugin-manifest/v1.json` parser enum 6→8（同步描述）。
- 单测 2 个（cvelist_v5 / attack_stix：正例 + count 漂移 + 非 5.x + 缺钉 +
  revoked 排除 + 非 bundle 拒绝），plugin-runtime --lib 38/38。
- `crates/wsw-runtime/src/scanner.rs`：catalog 计数断言改动态比对
  catalog.json entries 数（禁绝对数钉值，先例 world.run 门禁裁决）。

## 三源接入事实（全部钉定 + 三面 provenance）

| 源 | 插件 | 钉定 | 条目 | 解析耗时 |
| --- | --- | --- | --- | --- |
| CVE List V5 | knowledge.cve-v5 0.1.0 | release tag `cve_2026-11-29_1700Z` + HEAD commit `374c1aab…` + asset sha256 `631dd281…`（三重） | 144,449（2025+2026 窗口） | dry 33.8s / 实同步 34.2s |
| MITRE ATT&CK STIX | knowledge.attack-stix 0.1.1 | release v20.1 + release-time HEAD `f59b03ec…` + bundle sha256 `539a843a…` | 706 active techniques | 0.94s |
| PayloadsAllTheThings | knowledge.pat 0.1.1 | commit `08ea40e7…`（codeload tar.gz） | 142 篇 markdown | 0.10s |

- builders（scripts/security-intel/，B2 audited 清单已登记）：
  `build_cve_v5_package.py`（处理上游 zip 套 zip）、
  `build_attack_stix_package.py`、`build_pat_package.py`（文档收 docs/ 子目录，
  source_path 安全路径校验要求具名相对路径）。
- manifests：knowledge.cve-v5 / knowledge.attack-stix / knowledge.pat 三个新
  manifest（license: CVE-Terms-of-Use / MITRE-ATTACK-License / MIT）。
  local_dir 包不钉平台仓 HEAD（与 cisa-kev 同口径；上游 provenance 由
  capability kinds.source_commit 承载）。初版误钉上游 commit 触发
  pin_mismatch（local_dir HEAD 复核是对 rip 仓），已修正。
- 插件注册坑（环境事实）：uninstall 留 UNINSTALLED 墓碑行且 is_active 仍为
  1，get_active 按 is_active=1 取首行 → 旧 manifest 遮蔽新版本（sync 撞旧
  pin）；处置 = 墓碑行 is_active 置 0 + 版本号 bump 重装。

## 接入后账面

- KSE knowledge_source_entry：cisa-kev 1805 APPROVED、pocindex-kev 1296
  APPROVED、nuclei-templates 14111（552 APPROVED / 13559 DISCOVERED）、
  cve-v5 144,449 DISCOVERED、attack-stix 706 DISCOVERED、pat 142 DISCOVERED、
  awesome-hacking 84、secskills 101、tongui 74；三新插件全 ENABLED。
- manifests/plugins/catalog.json 重生成 6→9 条（catalog-verify ok）。
- 审核队列命令（人工执行）：
  `target/debug/rp-plugin --db migrations/dev-p6.db review knowledge.attack-stix --version 0.1.1 --keys T1548.002,... --status APPROVED --reason "..."`；
  CVE V5 建议走 M10 台账批次（按身份逐条）或分域批量 review。
- 检索投影：新条目 DISCOVERED 不进默认 lane（准入双闸），审核通过后
  `rp-search-index build --rebuild` 即入（零 schema 变更）。

## 审计面同步

audit_coverage_gaps.py SOURCE_MATRIX 与
ASSET-COVERAGE-GAP-2026-11-30.md 已更新：CVE V5 / ATT&CK / PAT 三源改为
"已接入（批 2，DISCOVERED 待审核）"；JSON 机器面重生成（含三插件 ENABLED
计数）。OSV / Atomic Red Team / OWASP / SecLists（资源面）/ HackTricks /
Sigma（许可）仍排队。

## 门禁

- clippy `--workspace --all-targets` 零警告；workspace 全量测试绿。
- B2 红线：三个 builder 登记audited_security_intel（先例链 PB-004 →
  audit_poc_governance.py → audit_coverage_gaps.py）。
- 红线面：integrations/rtis/ 零触碰；批 0 的 curation overlay 未动。
