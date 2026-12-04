#!/usr/bin/env python3
"""F5 Security Pack 域耦合静态检查器（arch_domain_coupling_check.py）。

职责：检查 core crate 源码里是否还硬编码 domain（Security Pack）的私有面字面量——
协议 / 路径 / 表名 / 载体。这是 F4 的 arch_dep_check.py（只查 Cargo.toml 依赖边）
的补充，专查源码语义耦合。

挂账基线：docs/architecture-3.0/audit-f5/coupling-baseline.json（5 条 DC-C1~DC-C5）。

退出码：
  0 = 通过（5 条规则全部 0 命中，core 已解耦 domain 私有面）
  1 = 判定失败（存在命中，迁移未完成）
  2 = 数据缺失（检查器自身报错：文件/基线缺失、正则非法）
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

DEFAULT_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BASELINE = (
    DEFAULT_ROOT / "docs" / "architecture-3.0" / "audit-f5" / "coupling-baseline.json"
)


def load_baseline(path: Path) -> dict:
    if not path.is_file():
        raise SystemExit(f"[arch_domain_coupling_check] 基线缺失: {path}")
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as e:
        raise SystemExit(f"[arch_domain_coupling_check] 基线 JSON 非法: {path}: {e}")
    if data.get("version") is None or not isinstance(data.get("entries"), list):
        raise SystemExit(f"[arch_domain_coupling_check] 基线结构非法: {path}")
    return data


def check_entry(root: Path, entry: dict) -> dict:
    """返回 {rule, file, hits: [{line, pattern, snippet}], ok: bool}"""
    rule = entry["rule"]
    rel = entry["location"]
    patterns = entry.get("patterns", [entry.get("pattern")])
    patterns = [p for p in patterns if p]

    f = root / rel
    if not f.is_file():
        return {
            "rule": rule,
            "file": rel,
            "hits": [],
            "ok": False,
            "error": f"文件缺失: {rel}",
        }

    text = f.read_text(encoding="utf-8")
    lines = text.splitlines()
    compiled = []
    for p in patterns:
        try:
            compiled.append(re.compile(p))
        except re.error as e:
            return {
                "rule": rule,
                "file": rel,
                "hits": [],
                "ok": False,
                "error": f"正则非法: {p!r}: {e}",
            }

    hits = []
    for idx, line in enumerate(lines, 1):
        for rgx in compiled:
            if rgx.search(line):
                hits.append(
                    {"line": idx, "pattern": rgx.pattern, "snippet": line.strip()}
                )
                break  # 一行命中一个 pattern 即可，不重复计数
    return {"rule": rule, "file": rel, "hits": hits, "ok": len(hits) == 0}


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--root", default=str(DEFAULT_ROOT), help="仓库根")
    ap.add_argument(
        "--baseline",
        default=str(DEFAULT_BASELINE),
        help="挂账基线 JSON 路径",
    )
    ap.add_argument("--json", action="store_true", help="机器可读 JSON 输出")
    args = ap.parse_args(argv)

    root = Path(args.root)
    baseline = load_baseline(Path(args.baseline))
    entries = baseline["entries"]

    results = [check_entry(root, e) for e in entries]
    data_errors = [r for r in results if "error" in r]
    violations = [r for r in results if r["ok"] is False and "error" not in r]

    payload = {
        "version": baseline.get("version"),
        "total": len(results),
        "violations": len(violations),
        "data_errors": len(data_errors),
        "results": results,
    }

    if args.json:
        print(json.dumps(payload, ensure_ascii=False, indent=2))
    else:
        for r in results:
            if "error" in r:
                print(f"[{r['rule']}] 数据缺失: {r['error']}")
            elif r["ok"]:
                print(f"[{r['rule']}] OK: {r['file']} (0 命中)")
            else:
                print(f"[{r['rule']}] VIOLATION: {r['file']} ({len(r['hits'])} 命中)")
                for h in r["hits"]:
                    print(f"    L{h['line']}: {h['snippet'][:100]}")
        print(
            f"\narch_domain_coupling_check: "
            f"violations={len(violations)} data_errors={len(data_errors)}"
        )

    if data_errors:
        return 2
    if violations:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
