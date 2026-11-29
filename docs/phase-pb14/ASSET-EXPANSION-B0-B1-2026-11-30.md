# 资产扩充批 0/1（2026-11-30）：M10 语料域权威通道 + 覆盖率缺口审计

来源：外部《RIP 工具库与知识库扩充》提案审阅（采纳"先审计再导入、按资产类
型分采集、不加新平台"，修正见 ASSET-COVERAGE-GAP-2026-11-30.md）。本批落地
批 0（在途收口）+ 批 1（审计）；批 2（CVE V5 / ATT&CK STIX 接入）为下一批。

## 批 0：M10 weapon/poc/poc_sensitive apply 权威通道（RTIS curation overlay）

权威落点裁决：V0014 注释所称权威存储"RTIS k_meta"的 RIP 侧替身 =
`integrations/rtis/curation/k_meta_overlay.json`（B5 红线明确排除的 RIP 自有
写面；RTIS 源库不可变，overlay 是 k_meta/k_relation 的治理投影）。rtis-redteam
KSE 同步不再是前置（KSE 路线废止，overlay 路线直达检索投影）。

- `crates/intel-db/src/batch_review.rs`：
  - apply 新增三域分支：candidate id 双词形归一（`rtis:poc:N` /
    `rtis-poc-N`）；APPROVED 追加 overlay `entries[]`（knowledge_id/code/
    original_category/technology_tags/rip_curation_provenance，code 取自
    RTIS poc 行，loader 校验一致性）；REJECTED 追加 `excluded_knowledge_ids[]`；
    DEFERRED 标 applied 权威侧不动；RTIS 行缺失按失败计（诚实面）。文件
    原子写（tmp+rename，updated_at 刷新）；PG 事务先释放再写文件（nuclei
    同款）。env：`RP_RTIS_DB`（缺省 integrations/rtis/knowledge.db）、
    `RP_SEARCH_CURATION_OVERLAY`（与 rp_server 同缺省）。
  - undo 同域回退：entries[] 按 rip_curation_provenance.batch_id 外科移除，
    excluded 按 id 撤销；台账回 PENDING。
  - dry-run routed 词形：三域 → "rtis_overlay"。
- `crates/search-engine/src/index.rs`：`load_rtis_candidate_weapons` 跳过
  excluded_knowledge_ids（可选键向后兼容）+ 单测
  `excluded_knowledge_ids_leave_candidate_lane`。
- 测试：`crates/intel-db/tests/batch_review_apply.rs` 新增
  `poc_apply_routes_to_rtis_overlay_and_undo`（临时 SQLite RTIS 夹具 + 临时
  overlay + env 覆盖，断言 curated 追加/排除/缺行失败/undo 外科回退）；原
  "未接线域"用例改名 `deferred_records_review_without_authoritative_change`
  （poc 已接线，ledger_only 词形仅存于未来域）。
- `manifests/plugins/catalog.json`：catalog-publish 重新生成，3→6 条
  （cisa-kev/pocindex-kev/nuclei-templates 入册；secskills community 覆盖；
  catalog-verify ok，content_sha256 重算）；wsw-runtime scanner 投影钉值
  3→6（注释注明随 catalog 演进）。

### 实库全链验证（rip-m4-personal-pg + 本机 overlay）

1. 真台账 dry-run：`poc-review-001-2026-11-27` routed=rtis_overlay。
2. APPROVED 回环：rtis-poc-900036（thinkphp RCE，不在既有 49 curated 内）
   decide→apply → overlay 50 entries（code 从语料行、tags 解析、provenance
   完整）→ undo → 49 entries 恢复，authoritative_reverted=1。
3. REJECTED 回环：rtis-poc-900020 → apply → excluded=[900020] → undo → 空。
4. 幂等面：rtis-poc-16（已在 curated 49 内）apply → overlay_writes=0 仍标
   applied（不重复追加）。
5. `validate_overlay.py` PASS（49 entries / 2 external / 25 relations）；
   `apps/server/selftest_poc_search.sh` 全 PASS（含源库与 overlay 不可变
   断言、lazy index 构建仅落一次性测试索引）。
6. 验证完成后 overlay 已 `git checkout` 恢复 HEAD 态（49 curated / 无
   excluded），台账经 undo 全回 PENDING（895 条基线不变）。

## 批 1：资产覆盖率缺口审计

- 新 `scripts/security-intel/audit_coverage_gaps.py`（只读；已按 B2 机制
  登记 audited_security_intel，见下）产出三地图：工具能力地图（32 rip.* +
  20 RTIS × 提案 14 工具，每项 已接入/半接入/缺失）、技能域地图（125 × 12
  桶）、知识源矩阵（提案 9 源 × 判定）+ 7 插件条目计数。
- 报告：`docs/knowledge-governance/ASSET-COVERAGE-GAP-2026-11-30.md` +
  `asset-coverage-gap-2026-11-30.json`。关键结论：nuclei/zap 已接入；
  subfinder/httpx/ffuf/sqlmap 半接入（RTIS registry 待升格 rip.* Manifest，
  B5 保护面 tools.json 不动）；katana/naabu/dnsx/trivy/amass 等缺失；
  知识源真缺口 = CVE V5 / ATT&CK STIX / OWASP / SecLists（资源面）/
  PayloadsAllTheThings；Sigma/HackTricks 许可缓引；OpenCTI/MISP 不引入；
  检测/蓝队技能域 0、云 3、代码审计 1 为技能层缺口。

## 门禁

- clippy `--workspace --all-targets` 零警告（CI -D warnings 口径达标）。
- `cargo test --offline --workspace` 全量绿（含 wsw scanner 钉值更新、
  search-engine 26/26、intel-db PG 门控 3/3）。
- B2/B5 红线不触：audit_coverage_gaps.py 落 scripts/security-intel/ → B2
  audited_security_intel 登记（先例 PB-004/audit_poc_governance.py）；
  integrations/rtis/ 仅 curation/ 验证后恢复 HEAD，零残留。

## 下一批（批 2）

CVE List V5（cvelist_v5_json parser + builder + 首包近年窗口）→ ATT&CK
STIX（technique_stix kind）→ SecLists 资源面 → PayloadsAllTheThings；
每源独立子批走"builder→包→install→sync 对账→审核队列→指标"管线。
