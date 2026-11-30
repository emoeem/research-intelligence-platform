# 资产覆盖率缺口专项审计（2026-11-30）

来源：外部《RIP 工具库与知识库扩充》提案的"资产缺口专项审计"建议；本报告用
只读审计脚本 `scripts/security-intel/audit_coverage_gaps.py`（机器可读面
`asset-coverage-gap-2026-11-30.json`）+ 会话实测固化。原则：先对账再导入，
每项给 已存在 / 半接入 / 缺失 / 缓引 / 不引入 判定，不冒充覆盖率数字。

## 1. 工具能力地图（提案 14 工具 × 现有双口径）

现有口径：rip.* Manifest 32 个（manifests/tools/，全 kind=tool）+ RTIS
tools.json 20 项（integrations/rtis/data/registry/tools.json）。两套口径并行，
合并建议见 §4。

| 提案工具 | 判定 | 依据 |
| --- | --- | --- |
| nuclei | 已接入 | rip.security.nuclei（T1，podman_host，egress_allowlist，digest 钉定）+ NucleiProvider/execute_nuclei 编排链 + WSW scanner |
| zap | 已接入 | rip.security.zap（T1）+ ZapProvider/execute_zap + rip-zap 镜像族（WSW-7） |
| subfinder | 半接入 | RTIS tools.json 在册（未安装态），无 rip.* Manifest |
| httpx | 半接入 | 同上（tools.json 名 pd-httpx） |
| ffuf / sqlmap | 半接入 | 同上 |
| nmap / gogo / fscan / hashcat / chisel 等非提案项 | 半接入 | RTIS tools.json 其余 14 项 |
| katana / naabu / dnsx / interactsh / uncover / notify / amass / trivy | 缺失 | 无 Manifest、无 registry 项，仅技能文档/治理候选提及 |

**升格车道**（RTIS tools.json 20 项全部待升格 rip.* Manifest）：优先序按提案
P0-3 与本机纪律 = subfinder → httpx → ffuf → sqlmap（T1/T2 + egress
allowlist + budget 帽 + last_verified 探针，podman_host 派发）；naabu/dnsx
等在提案第二波。

## 2. 知识领域地图（125 技能 × 域）

| 域 | 数量 | 判定 |
| --- | --- | --- |
| Web/API 与通用挖掘（hunt-*/framework-* 等） | 69 | 主力，超配 |
| 信息收集/资产发现 | 14 | 足量 |
| 内网/AD/Windows | 9 | 足量 |
| 隧道/代理/C2 | 7 | 足量 |
| 移动安全 | 9 | 存在（android/apk/miniprogram） |
| 云安全 | 3 | 薄弱（提案 P1 云安全方向的真缺口） |
| Linux 提权 | 1 | 薄弱 |
| 代码审计/供应链 | 1 | 薄弱 |
| 取证/恶意软件 | 1（evidence-hygiene，属证据管理） | 缺口 |
| 密码与凭据 | 1 | 薄弱 |
| 检测/蓝队 | 0 | 完全空白（Sigma 引入后随批次补） |
| 其他（报告/OPSEC/LLM 等） | 10 | n/a |

知识源现状（KSE knowledge_source_entry，2026-11-30 批 2 后实测）：cisa-kev
1805 APPROVED、pocindex-kev 1296 APPROVED、nuclei-templates 14111（552
APPROVED / 13559 DISCOVERED）、cve-v5 144,449 DISCOVERED（批 2）、attack-stix
706 DISCOVERED（批 2）、pat 142 DISCOVERED（批 2）、rtis-redteam 0、
awesome-hacking 84、secskills 101、tongui 74；插件 catalog 9 条（批 2 新增
3 条目）。M10 台账 895 条全 PENDING（批 0 已接
weapon/poc/poc_sensitive → curation overlay 权威通道）。

## 3. 知识源缺口矩阵（提案 9 源）

| 来源 | 判定 | 依据 / 接入方式 |
| --- | --- | --- |
| CISA KEV | 已存在 | knowledge.cisa-kev 0.1.2 |
| Nuclei 模板 | 已存在 | 14111 条 + M10 审核路由 |
| PoCIndex 元数据 | 已存在 | knowledge.pocindex-kev 0.1.0 |
| CVE List V5 | 已接入（批 2，DISCOVERED 待审核） | knowledge.cve-v5：2025+2026 窗口 144,449 条（release tag+commit+asset sha256 三重钉定）；新 parser `cvelist_v5_json`；2024 及更早回填另批 |
| MITRE ATT&CK STIX | 已接入（批 2，DISCOVERED 待审核） | knowledge.attack-stix：706 active techniques（release v20.1 钉定）；parser `attack_stix_json` 复用 catalog_entry 免 schema 迁移；实体图 relation 另批 |
| OWASP Cheat Sheets | 已接入（批 4，APPROVED） | knowledge.owasp-cheatsheets 0.1.0：142 篇 cheatsheets（commit f9bd7a92 钉定，CC-BY-SA-4.0），document_markdown |
| SecLists | 缺失（资源面） | 走 resource/wordlist 体系，不做知识卡 |
| PayloadsAllTheThings | 已接入（批 2，DISCOVERED 待审核） | knowledge.pat：142 篇 markdown 方法文档（commit 钉定），document_markdown 按相对路径条目化 |
| Sigma | 缓引 | DRL 1.1 许可审查前置 |
| HackTricks | 缓引 | 混合许可/第三方材料审查前置 |
| OSV / Atomic Red Team / MobSF / Semgrep / YARA / 取证类 | 排队 | P1，随批 1 结论定序 |
| OpenCTI / MISP | 不引入 | 只借鉴模型；不部署第二平台 |

接入清单（每源统一管线）：builder 脚本 → 钉定包（checksums + manifest pin）
→ `rp-plugin install --package` → `sync --dry-run` 对账 → 实同步 → 审核队列
→ ingest 报告指标（解析成功率 / 来源可追溯 100% / license 100% / 重复率）。
GitHub pack 截断用 codeload 绕法（既定）。

## 4. 双口径合并建议

RTIS tools.json 与 rip.* 32 Manifest 是两套并行工具口径（检索投影已统一到
rip.* 面）。建议：RTIS CLI 按 §1 升格车道逐个落 rip.* Manifest（运行时
podman_host/python_worker adapter 既有），升格完成后 tools.json 降级为
RTIS kit 内部清单（B5 红线保护面不动），检索与派发一律走 rip.* 口径。

## 5. 在途缺口（先于新增来源）

- M10 台账 895 条待人工审核（批 0 已接 apply 权威通道：nuclei→KSE、
  vulnerability→V0012 身份源评估、weapon/poc/poc_sensitive→curation overlay、
  skill_relation_*→knowledge_relations）。
- skill→tool 146 候选 0 批准（required_tools/knowledge_refs=0）：审核后经
  rp-skill-map 投影。
- 检索质量剩余缺口（M8 遗留）：zabbix 类 POC 默认 lane 覆盖、quantum 弃权
  阈值、人工 qrel 标注（44 查询，待用户）。
