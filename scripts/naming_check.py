#!/usr/bin/env python3
"""命名规范机器判据（ADR-001）。

把「crate / 二进制 / manifest id 该怎么命名」从口头约定变成退出码：

    python3 scripts/naming_check.py            # 人读
    python3 scripts/naming_check.py --json     # 机读

退出码：0 全合规 / 1 有违规 / 2 数据缺失（读不到 layers.json 或 manifests）。

设计取舍：
- 只判「规则明确无歧义」的三件事：crate 名与 owner 的关系、bin 前缀与 owner 的
  关系、manifest id 的命名空间封闭性。不判描述文字、不加审美规则。
- 历史遗留用白名单显式登记（rt 命令、现存的 rp-* 二进制），白名单里的每一条都
  必须在 ADR-001 写明理由 —— 白名单不是垃圾桶，是「已知且已接受的技术债」。
- 修这个文件的动机：仓里 `rp-` 与 `rip` 两套缩写并行，没人能说清何时用哪个，
  结果 core crate 里混进了 `rip-semgrep-guard`。规则写进 CI 才不会再次漂移。
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LAYERS = ROOT / "docs/architecture-3.0/audit-f4/layers.json"
MANIFEST_DIR = ROOT / "manifests/tools"

# ADR-001 §3：manifest id 的域是封闭集合，新增需先改 ADR。
MANIFEST_DOMAINS = {
    "archive", "crack", "doc", "kb", "knowledge", "media",
    "net", "ops", "recon", "security", "text", "web", "wsw",
}

# ADR-001 §3 豁免清单：每条都必须在 ADR 里写明理由。
BIN_EXEMPT = {
    # rtis-kit 的历史命令名。被 selftest_rt4.sh / rp-agent.rs / rtis.rs 等 6 处
    # 硬引用，改名要同步外部脚本，收益不抵风险。
    "rt",
}


def load_owner_map() -> dict[str, str]:
    if not LAYERS.exists():
        sys.exit(f"naming_check: 缺分层数据 {LAYERS}")
    data = json.loads(LAYERS.read_text(encoding="utf-8"))
    return {name: spec.get("owner", "?") for name, spec in data.get("crates", {}).items()}


def parse_crate(cargo: Path) -> tuple[str, str, list[str]]:
    """返回 (包名, 目录名, 所有 bin 名)。"""
    text = cargo.read_text(encoding="utf-8")
    m = re.search(r'^name\s*=\s*"([^"]+)"', text, re.MULTILINE)
    pkg = m.group(1) if m else cargo.parent.name
    # [[bin]] 块里的 name；避免匹配到 [package] 的 name
    bins = re.findall(r'\[\[bin\]\][^\[]*?^name\s*=\s*"([^"]+)"', text, re.MULTILINE | re.DOTALL)
    return pkg, cargo.parent.name, bins


def expected_bin_prefix(owner: str, pkg: str) -> str | None:
    """按 ADR-001 给出期望前缀；None = 该 crate 无前缀约束。"""
    if owner == "core":
        return "rp-"
    if owner == "domain":
        for prefix in ("rtis", "wsw"):
            if pkg.startswith(prefix):
                return prefix + "-"
    return None


def check_bins(owners: dict[str, str]) -> list[str]:
    problems: list[str] = []
    for cargo in sorted((ROOT / "crates").glob("*/Cargo.toml")):
        pkg, crate_dir, bins = parse_crate(cargo)
        owner = owners.get(pkg)
        if owner is None:
            problems.append(f"[R-CRATE-UNKNOWN] crates/{crate_dir} 的包名 {pkg} 不在 layers.json 里")
            continue

        # crate 名与 owner 的关系：domain 必须带域前缀，core 不应带 rp-/rip- 前缀
        if owner == "domain" and not pkg.startswith(("rtis-", "wsw-")):
            problems.append(f"[R-CRATE-PREFIX] {crate_dir} 是 domain 包，应带 rtis-/wsw- 前缀（现为 {pkg}）")
        if owner == "core" and pkg.startswith(("rtis-", "wsw-")):
            problems.append(f"[R-CRATE-PREFIX] {crate_dir} 是 core 包，不应带域前缀（现为 {pkg}）")

        want = expected_bin_prefix(owner, pkg)
        if want is None:
            continue
        for b in bins:
            if b in BIN_EXEMPT:
                continue
            if not b.startswith(want):
                problems.append(
                    f"[R-BIN-PREFIX] {crate_dir}（{owner}）的 bin `{b}` 不符合前缀 `{want}*`"
                    f"（ADR-001 §3；若确需豁免，先在 ADR-001 登记）"
                )
    return problems


def check_manifests() -> list[str]:
    problems: list[str] = []
    if not MANIFEST_DIR.exists():
        return [f"[R-MANIFEST-MISSING] 找不到 {MANIFEST_DIR}"]

    seen: dict[str, str] = {}
    for f in sorted(MANIFEST_DIR.glob("*.json")):
        data = json.loads(f.read_text(encoding="utf-8"))
        mid = data.get("id", "")
        parts = mid.split(".")
        if len(parts) < 3 or parts[0] != "rip":
            problems.append(f"[R-MANIFEST-ID] {f.name} 的 id `{mid}` 不符合 `rip.<域>.<条目>`")
            continue
        if parts[1] not in MANIFEST_DOMAINS:
            problems.append(
                f"[R-MANIFEST-DOMAIN] {f.name} 的域 `{parts[1]}` 不在封闭集合内"
                f"（新增域需先改 ADR-001）"
            )
        if mid != f.stem:
            problems.append(f"[R-MANIFEST-FILE] {f.name} 的 id `{mid}` 与文件名不一致")
        if mid in seen:
            problems.append(f"[R-MANIFEST-DUP] id `{mid}` 同时出现在 {seen[mid]} 和 {f.name}")
        seen[mid] = f.name
    return problems


def main() -> int:
    ap = argparse.ArgumentParser(description="ADR-001 命名规范检查")
    ap.add_argument("--json", action="store_true", help="输出 JSON")
    args = ap.parse_args()

    owners = load_owner_map()
    problems = check_bins(owners) + check_manifests()

    if args.json:
        print(json.dumps({"violations": len(problems), "problems": problems}, ensure_ascii=False, indent=2))
    elif problems:
        print(f"naming_check: {len(problems)} 处违规")
        for p in problems:
            print(f"  {p}")
    else:
        print("naming_check: OK —— crate/bin/manifest 命名全部符合 ADR-001")

    return 0 if not problems else 1


if __name__ == "__main__":
    sys.exit(main())
