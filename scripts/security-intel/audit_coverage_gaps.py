#!/usr/bin/env python3
"""Read-only asset-coverage-gap audit: tool capability map, skill domain map,
and knowledge-source gap matrix against the 2026-11-30 external expansion
proposal. Extends audit_asset_domains.py with verdict fields; never executes
scraped content and never writes outside --output."""
from __future__ import annotations
import argparse, json, sqlite3
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
TOOL_MANIFESTS = ROOT / "manifests/tools"
RTIS_TOOLS = ROOT / "integrations/rtis/data/registry/tools.json"
SKILLS_DIR = ROOT / "integrations/rtis/skills"
PLUGIN_DB = ROOT / "migrations/dev-p6.db"

# 外部扩充提案（2026-11-30）第一批 16 工具比对基准。
PROPOSED_TOOLS: dict[str, str] = {
    "subfinder": "被动子域名发现", "dnsx": "DNS 解析", "naabu": "端口扫描",
    "httpx": "HTTP 探测", "katana": "Web 爬取", "nuclei": "模板化漏扫",
    "interactsh": "OAST", "uncover": "搜索引擎查询", "notify": "通知",
    "amass": "攻击面映射", "zap": "Web 动态测试", "ffuf": "Fuzzing",
    "sqlmap": "SQL 注入", "trivy": "供应链/容器扫描",
}
# RTIS 别名（tools.json 的 id 命名与社区名不同处）。
RTIS_ALIASES = {"httpx": ("pd-httpx", "httpx"), "frpc": ("frp", "frpc")}

# 技能域分桶（文件名前缀映射；未命中入 other）。
SKILL_DOMAINS: list[tuple[str, tuple[str, ...]]] = [
    ("信息收集/资产发现", ("active-scan", "asc-fast-hunt", "asset-correlation",
     "cn-fingerprint", "fofa", "hunter-recon", "nuclei-scan", "passive-recon",
     "quake-recon", "recon-js", "recon-pipeline", "web2-recon", "web-fingerprint",
     "zoomeye")),
    ("内网/AD/Windows", ("ad-attacks", "ad-credential", "exchange-attack",
     "fscan-intranet", "gogo-intranet", "iot-snmp", "lateral-movement",
     "windows-privesc", "windows-reverse")),
    ("Linux 提权", ("linux-privesc",)),
    ("云安全", ("cloud-ak-sk", "cloud-infra", "docker-k8s")),
    ("移动安全", ("android", "apk", "mobile-app-test", "miniprogram")),
    ("代码审计/供应链", ("source-code-audit",)),
    ("取证/恶意软件", ("volatility", "velociraptor", "evidence-hygiene")),
    ("密码与凭据", ("credential-attack", "hashcat")),
    ("隧道/代理/C2", ("c2-framework", "chisel-tunnel", "cn-proxy-pool",
     "frp-tunnel", "suo5-tunnel", "vps-reverse-shell", "shell-handler")),
    ("检测/蓝队", ("sigma", "detection", "blue-team", "ir-playbook")),
]

# 提案 9 知识源 → RIP 现状判定（依据 2026-11-30 实测，as_of 固化）。
SOURCE_MATRIX: list[dict[str, str]] = [
    {"source": "CISA KEV", "verdict": "已存在", "evidence": "knowledge.cisa-kev 1805 条 APPROVED，KSE+检索投影+CVE 精确 lane"},
    {"source": "PoCIndex 风险元数据", "verdict": "已存在", "evidence": "knowledge.pocindex-kev 1296 条 APPROVED"},
    {"source": "Nuclei 模板", "verdict": "已存在", "evidence": "knowledge.nuclei-templates 14111 条（552 APPROVED），批次审核路由已接"},
    {"source": "MITRE ATT&CK STIX", "verdict": "已接入（批 2，DISCOVERED 待审核）", "evidence": "knowledge.attack-stix 0.1.1：706 active techniques（release v20.1 钉定），catalog_entry parser attack_stix_json，复用免 schema 迁移"},
    {"source": "CVE List V5", "verdict": "已接入（批 2，DISCOVERED 待审核）", "evidence": "knowledge.cve-v5 0.1.0：2025+2026 窗口 144,449 条（release tag+commit+asset sha256 三重钉定），catalog_entry parser cvelist_v5_json；2024 及更早回填为后续批"},
    {"source": "PayloadsAllTheThings", "verdict": "已接入（批 2，DISCOVERED 待审核）", "evidence": "knowledge.pat 0.1.1：142 篇 markdown 方法文档（commit 钉定），document_markdown parser markdown_doc"},
    {"source": "OSV", "verdict": "缺失", "evidence": "供应侧面与 cargo-deny 分工未定，排 P1"},
    {"source": "Sigma", "verdict": "缺失（许可待审）", "evidence": "DRL 1.1 许可审查前置，缓引"},
    {"source": "OWASP Cheat Sheets", "verdict": "已接入（批 4，APPROVED）", "evidence": "knowledge.owasp-cheatsheets 0.1.0：142 篇 cheatsheets（commit f9bd7a92 钉定，CC-BY-SA-4.0），document_markdown parser markdown_doc"},
    {"source": "SecLists", "verdict": "缺失（资源面）", "evidence": "进 resource/wordlist 体系（resource 表 81 目录），不做知识卡"},
    {"source": "Atomic Red Team", "verdict": "缺失", "evidence": "MIT；Test Case 型，排 P1"},
    {"source": "HackTricks", "verdict": "缺失（来源待审）", "evidence": "混合许可/第三方材料，缓引"},
    {"source": "OpenCTI / MISP", "verdict": "不引入", "evidence": "只借鉴模型；不部署第二平台"},
]


def rip_manifest_tools() -> dict[str, dict[str, Any]]:
    out: dict[str, dict[str, Any]] = {}
    for path in sorted(TOOL_MANIFESTS.glob("*.json")) + sorted(TOOL_MANIFESTS.glob("*.yaml")):
        try:
            body = path.read_text(encoding="utf-8")
        except OSError:
            continue
        if path.suffix == ".json":
            doc: Any = json.loads(body)
        else:
            import yaml  # type: ignore
            doc = yaml.safe_load(body)
        tool_id = doc.get("tool_id") or doc.get("id")
        if not tool_id:
            continue
        out[tool_id] = {
            "manifest": str(path.relative_to(ROOT)),
            "family": doc.get("family") or doc.get("category"),
            "permission_level": doc.get("permission_level"),
        }
    return out


def rtis_registry_tools() -> list[dict[str, Any]]:
    if not RTIS_TOOLS.is_file():
        return []
    data = json.loads(RTIS_TOOLS.read_text(encoding="utf-8"))
    items = data.get("items", data.get("tools", data if isinstance(data, list) else []))
    return [
        {"tool_id": t.get("tool_id") or t.get("name") or t.get("id"),
         "category": t.get("category") or t.get("purpose"),
         "health": t.get("health") or ("installed" if t.get("installed") else "not_installed")}
        for t in items
    ]


def skill_domain_map() -> dict[str, Any]:
    files = sorted(p.stem for p in SKILLS_DIR.glob("*.md"))
    buckets: dict[str, list[str]] = {label: [] for label, _ in SKILL_DOMAINS}
    buckets["Web/API 与通用挖掘"] = []
    buckets["其他"] = []
    known_prefixes = {p for _, prefs in SKILL_DOMAINS for p in prefs}
    for name in files:
        hit = False
        for label, prefixes in SKILL_DOMAINS:
            if any(name.startswith(p) or p in name for p in prefixes):
                buckets[label].append(name)
                hit = True
                break
        if not hit:
            # Web/API 大桶：hunt-*/framework-*/api|auth|injection|ssrf|xss|
            # webshell|deserialization|dir-bruteforce|waf|confluence 等。
            if any(k in name for k in (
                    "hunt-", "framework-", "api", "auth", "injection", "ssrf",
                    "xss", "webshell", "deserialization", "dir-bruteforce",
                    "waf", "confluence", "unauth", "file-handling", "edge-vpn",
                    "browser-automation", "bb-methodology", "src-")):
                buckets["Web/API 与通用挖掘"].append(name)
            else:
                buckets["其他"].append(name)
    unused = {p for _, prefs in SKILL_DOMAINS for p in prefs} - known_prefixes
    return {
        "total": len(files),
        "domains": {k: len(v) for k, v in buckets.items()},
        "bucket_files": buckets,
        "note": f"prefix table未命中兜底为 Web/API 或 其他（{len(unused)} 前缀常驻）",
    }


def active_plugins() -> list[dict[str, Any]]:
    if not PLUGIN_DB.is_file():
        return []
    c = sqlite3.connect(f"file:{PLUGIN_DB.resolve()}?mode=ro", uri=True)
    c.row_factory = sqlite3.Row
    rows = [dict(r) for r in c.execute(
        "SELECT plugin_id, version, state, is_active, governance FROM plugin")]
    counts: dict[str, dict[str, Any]] = {}
    for r in rows:
        pid = r["plugin_id"]
        n = c.execute(
            "SELECT count(*) FROM knowledge_source_entry WHERE plugin_id=? AND plugin_version=?",
            (pid, r["version"])).fetchone()[0]
        st = dict(c.execute(
            "SELECT review_status, count(*) n FROM knowledge_source_entry "
            "WHERE plugin_id=? AND plugin_version=? GROUP BY 1",
            (pid, r["version"])).fetchall())
        counts[pid] = {"plugin_id": pid, "version": r["version"], "state": r["state"],
                       "is_active": r["is_active"], "entries": n, "review_status": st}
    return [counts[k] for k in sorted(counts)]


def audit() -> dict[str, Any]:
    manifest_tools = rip_manifest_tools()
    rtis_tools = rtis_registry_tools()
    rtis_ids = {t["tool_id"] for t in rtis_tools}
    tool_map: dict[str, dict[str, Any]] = {}
    for name, purpose in PROPOSED_TOOLS.items():
        alias_ids = RTIS_ALIASES.get(name, (name,))
        has_manifest = any(name in tid or any(a in tid for a in alias_ids)
                           for tid in manifest_tools)
        in_rtis = bool(rtis_ids & set(alias_ids)) or name in rtis_ids
        if name == "nuclei" or (name == "zap" and has_manifest):
            verdict = "已接入（rip.* Manifest + adapter）"
        elif has_manifest:
            verdict = "已接入（rip.* Manifest）"
        elif in_rtis:
            verdict = "半接入（RTIS tools.json，待升格 rip.* Manifest）"
        else:
            verdict = "缺失（无 Manifest、无 registry 项）"
        tool_map[name] = {"purpose": purpose, "verdict": verdict,
                          "manifest_tool_ids": [tid for tid in manifest_tools
                                                if name in tid or any(a in tid for a in alias_ids)]}
    return {
        "as_of": "2026-11-30",
        "mode": "read-only",
        "tool_capability_map": {
            "rip_manifest_count": len(manifest_tools),
            "rtis_registry_count": len(rtis_tools),
            "proposed": tool_map,
            "upgrade_lane": [t["tool_id"] for t in rtis_tools],
            "note": "双口径（rip.* 32 vs RTIS 20）合并建议：RTIS CLI 逐个升格 rip.* Manifest 后退役 tools.json 独立口径，由检索投影统一承载",
        },
        "skill_domain_map": skill_domain_map(),
        "knowledge_source_matrix": SOURCE_MATRIX,
        "active_plugins": active_plugins(),
    }


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--output", type=Path, help="Write JSON report; stdout otherwise")
    a = ap.parse_args()
    result = audit()
    rendered = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if a.output:
        a.output.parent.mkdir(parents=True, exist_ok=True)
        a.output.write_text(rendered, encoding="utf-8")
        print(f"written: {a.output}")
    else:
        print(rendered)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
