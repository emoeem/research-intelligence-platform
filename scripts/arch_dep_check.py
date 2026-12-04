#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F4 依赖方向静态检查（L1 边界 + L2 契约 + L3/L4 只约束方向）。

判据来源：docs/architecture-3.0/audit-f1/04-dependency-graph.md §4.0 的三条判据
（①方向逆序 ②同质职责 ③可消除，三条同时成立才算分层违规）。本脚本只落地其中
**可机器判定**的部分；需要人判的「同质职责 / 可消除」留在 03-registry 登记表里。

规则（编号即输出里的 code，可被 CI 与报告直接引用）：

    R-LAYER-DIR          方向逆序：layer(依赖方) < layer(被依赖方)。
    R-OWNER-DIR          归属逆序：owner=core（通用内核）依赖 owner=domain（领域包）。
    R-SAMELAYER-UNSIGNED 同层依赖未登记契约：同层边必须逐条写进 layers.json
                         的 sameLayerContract（「同层按契约依赖」）。
    R-CONTRACT-STALE     契约登记仍在，但代码里已无这条同层边。
    R-FOUNDATION-IMPURE  L0 地基依赖了非 L0（地板必须自己站住）。
    R-UNKNOWN-CRATE      出现分层数据里没有的包：分层表没覆盖就等于没有约束。
    R-BASELINE-NEW       出现基线里没有的 normal 依赖边（新增即失败）。
    R-BASELINE-STALE     基线登记仍在，但代码里已无这条边（要求显式收口）。

口径（沿用 F1 定案，不得擅自放宽）：
  * kind=dev / build 不参与分层违规判定。F1 04 §2.2：Cargo 允许 dev-dep 环，
    它是测试装配需要，不代表运行时依赖方向；dev 边全部登记但不判违规。
    `--strict-dev` 可临时打开这条判定（用于评估，不作为 CI 默认）。
  * 内部边判定同时支持 `path = "..."`、`{ workspace = true }`、改名依赖
    （`package = "..."`）与 `[target.*.dependencies]`。
  * Python 侧 `workers/`、`scripts/`、`integrations/` 的模块内 import 同样纳入
    判定，edge key 带 `py:` 前缀（例如 `py:catalog -> py:parsing`）。

用法：
    python3 scripts/arch_dep_check.py                    # 人读，退出码 0/1
    python3 scripts/arch_dep_check.py --json             # 机器读
    python3 scripts/arch_dep_check.py --root DIR         # 换仓库根（负控用）
    python3 scripts/arch_dep_check.py --update-baseline  # 重写基线（需人复核）
    python3 scripts/arch_dep_check.py --strict-dev       # 把 dev 边也纳入判定

退出码：0 = 通过；1 = 失败；2 = 数据文件错误。
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_LAYERS = "docs/architecture-3.0/audit-f4/layers.json"
DEFAULT_BASELINE = "docs/architecture-3.0/audit-f4/dependency-baseline.json"

KIND_NORMAL = "normal"
KIND_DEV = "dev"
KIND_BUILD = "build"

# 参与判定的 kind。dev/build 见模块 docstring 口径。
JUDGED_KINDS: tuple[str, ...] = (KIND_NORMAL,)

PY_ROOT_MARK = "py:"


@dataclass(frozen=True, order=True)
class Edge:
    """一条内部依赖边。Python 侧的 src/dst 带 `py:` 前缀。"""

    src: str
    dst: str
    kind: str = KIND_NORMAL
    site: str = ""

    @property
    def key(self) -> str:
        return f"{self.src} -> {self.dst}"


@dataclass
class Finding:
    rule: str
    edge: str
    detail: str

    def as_dict(self) -> dict:
        return {"rule": self.rule, "edge": self.edge, "detail": self.detail}


# --------------------------------------------------------------------------
# Rust 依赖图采集
# --------------------------------------------------------------------------


def _dep_kind(section: str) -> str:
    if section.startswith("dev-dependencies"):
        return KIND_DEV
    if section.startswith("build-dependencies"):
        return KIND_BUILD
    return KIND_NORMAL


def _iter_dep_tables(manifest: dict):
    """遍历 manifest 里所有依赖表（含 [target.*.dependencies] 变体）。

    yield (section_name, dep_name, spec)
    """
    for key, value in manifest.items():
        if key in ("dependencies", "dev-dependencies", "build-dependencies"):
            if isinstance(value, dict):
                for dep_name, spec in value.items():
                    yield key, dep_name, spec
        elif key == "target" and isinstance(value, dict):
            for sub in value.values():
                if not isinstance(sub, dict):
                    continue
                for sub_key, sub_value in sub.items():
                    if sub_key in (
                        "dependencies",
                        "dev-dependencies",
                        "build-dependencies",
                    ) and isinstance(sub_value, dict):
                        for dep_name, spec in sub_value.items():
                            yield f"target.{sub_key}", dep_name, spec


def collect_members(root: Path) -> dict[str, Path]:
    """workspace members → {package_name: 相对目录}。"""
    root_manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    members = root_manifest.get("workspace", {}).get("members", [])
    if not members:
        raise SystemExit(f"[arch_dep_check] {root}/Cargo.toml 没有 [workspace] members")
    out: dict[str, Path] = {}
    for member in members:
        rel = Path(member)
        manifest_path = root / rel / "Cargo.toml"
        if not manifest_path.exists():
            raise SystemExit(f"[arch_dep_check] member 缺 Cargo.toml: {manifest_path}")
        name = tomllib.loads(manifest_path.read_text(encoding="utf-8"))["package"]["name"]
        out[name] = rel
    return out


def workspace_path_deps(root: Path) -> set[str]:
    """[workspace.dependencies] 里声明为内部 path 依赖的包名。"""
    root_manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    out: set[str] = set()
    for name, spec in (root_manifest.get("workspace", {}).get("dependencies") or {}).items():
        if isinstance(spec, dict) and "path" in spec:
            out.add(name)
    return out


def collect_crate_edges(root: Path) -> tuple[dict[str, Path], list[Edge]]:
    members = collect_members(root)
    member_names = set(members)
    member_dirs = {(root / rel).resolve() for rel in members.values()}
    ws_path = workspace_path_deps(root)

    edges: list[Edge] = []
    for name, rel in members.items():
        manifest = tomllib.loads((root / rel / "Cargo.toml").read_text(encoding="utf-8"))
        for section, dep_name, spec in _iter_dep_tables(manifest):
            real = dep_name
            if isinstance(spec, dict) and "package" in spec:
                real = spec["package"]
            target = real if real in member_names else dep_name
            internal = target in member_names
            if isinstance(spec, dict) and "path" in spec:
                internal = (root / rel / spec["path"]).resolve() in member_dirs
            elif isinstance(spec, dict) and spec.get("workspace") is True:
                internal = internal or dep_name in ws_path
            if not internal:
                continue
            edges.append(
                Edge(
                    src=name,
                    dst=target,
                    kind=_dep_kind(section),
                    site=f"{rel}/Cargo.toml[{section}]",
                )
            )
    edges.sort()
    return members, edges


# --------------------------------------------------------------------------
# Python 依赖图采集
# --------------------------------------------------------------------------

_PY_IMPORT_RE = re.compile(
    r"^\s*(?:from\s+(?P<from>[A-Za-z_][\w]*)\s+import|import\s+(?P<import>[A-Za-z_][\w]*(?:\s*,\s*[A-Za-z_][\w]*)*))",
    re.MULTILINE,
)


def collect_python_edges(root: Path, python_modules: dict) -> list[Edge]:
    """模块名 → 模块名的内部 import 边。只认 layers.json 里登记过的模块。"""
    by_name: dict[str, str] = {}
    for rel, meta in python_modules.items():
        by_name[meta["module"]] = rel

    edges: list[Edge] = []
    for rel, meta in python_modules.items():
        if rel.endswith(".mjs"):
            continue
        path = root / rel
        if not path.exists():
            raise SystemExit(f"[arch_dep_check] pythonModules 里的文件不存在: {rel}")
        text = path.read_text(encoding="utf-8", errors="replace")
        for match in _PY_IMPORT_RE.finditer(text):
            if match.group("from"):
                names = [match.group("from")]
            else:
                names = [n.strip() for n in match.group("import").split(",")]
            for name in names:
                if name not in by_name or name == meta["module"]:
                    continue
                edges.append(
                    Edge(
                        src=f"{PY_ROOT_MARK}{meta['module']}",
                        dst=f"{PY_ROOT_MARK}{name}",
                        kind=KIND_NORMAL,
                        site=f"{rel}[{name}]",
                    )
                )
    # 去重（同一对模块多处 import 只算一条边）
    unique: dict[str, Edge] = {}
    for edge in edges:
        unique.setdefault(edge.key, edge)
    return [unique[k] for k in sorted(unique)]


# --------------------------------------------------------------------------
# 判据
# --------------------------------------------------------------------------


def load_layers(path: Path) -> dict:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        raise SystemExit(f"[arch_dep_check] 缺分层数据文件: {path}") from None
    except json.JSONDecodeError as exc:
        raise SystemExit(f"[arch_dep_check] 分层数据不是合法 JSON: {path}: {exc}") from None
    for key in ("crates", "pythonModules", "sameLayerContract"):
        if key not in data:
            raise SystemExit(f"[arch_dep_check] 分层数据缺字段 {key}: {path}")
    return data


class LayerBook:
    """把 layers.json 摊平成「名字 → (layer, owner)」，Rust 与 Python 共用。"""

    def __init__(self, layers: dict) -> None:
        self.crates: dict[str, dict] = layers["crates"]
        self.python: dict[str, dict] = layers["pythonModules"]
        self.contract: set[str] = {item["edge"] for item in layers["sameLayerContract"]}

    def meta(self, name: str) -> dict | None:
        if name.startswith(PY_ROOT_MARK):
            mod = name[len(PY_ROOT_MARK) :]
            for meta in self.python.values():
                if meta["module"] == mod:
                    return meta
            return None
        return self.crates.get(name)

    def render(self, name: str) -> str:
        if name.startswith(PY_ROOT_MARK):
            return f"{name[len(PY_ROOT_MARK) :]}（python）"
        return name


def _same_layer(edge: Edge, book: LayerBook) -> bool:
    """两端都在分层表里且层相同。未登记的包不参与统计（它已经由 R-UNKNOWN-CRATE 报出，
    这里再抛异常会让一次「漏登记」变成 traceback 而不是可读失败）。"""
    src = book.meta(edge.src)
    dst = book.meta(edge.dst)
    if src is None or dst is None:
        return False
    return int(src["layer"]) == int(dst["layer"])


def find_violations(edges: list[Edge], book: LayerBook) -> list[Finding]:
    """纯规则判定：只回答「这条边违不违反分层」，不看基线豁免。"""
    findings: list[Finding] = []
    for edge in edges:
        src_meta = book.meta(edge.src)
        dst_meta = book.meta(edge.dst)
        if src_meta is None or dst_meta is None:
            findings.append(
                Finding(
                    "R-UNKNOWN-CRATE",
                    edge.key,
                    f"分层数据里没有这个包（{edge.site}）：没覆盖就等于没有约束",
                )
            )
            continue
        if edge.kind not in JUDGED_KINDS:
            continue  # dev/build 不判违规

        src_layer, dst_layer = int(src_meta["layer"]), int(dst_meta["layer"])
        signed = edge.key in book.contract

        # R-FOUNDATION-IMPURE：比方向逆序更具体，先报
        if src_layer == 0 and dst_layer != 0:
            findings.append(
                Finding(
                    "R-FOUNDATION-IMPURE",
                    edge.key,
                    f"L0 地基 {book.render(edge.src)} 依赖 L{dst_layer} "
                    f"{book.render(edge.dst)}（{edge.site}）：地板必须自己站住",
                )
            )
            continue

        # R-LAYER-DIR：低层反向依赖高层
        if src_layer < dst_layer:
            findings.append(
                Finding(
                    "R-LAYER-DIR",
                    edge.key,
                    f"L{src_layer} 依赖 L{dst_layer}（{edge.site}）：低层反向依赖高层，"
                    f"高层可以看见低层，反向不行",
                )
            )
            continue

        # 同层：必须签约
        if src_layer == dst_layer:
            if not signed:
                findings.append(
                    Finding(
                        "R-SAMELAYER-UNSIGNED",
                        edge.key,
                        f"同层 L{src_layer} 依赖未登记 sameLayerContract（{edge.site}）："
                        f"同层边必须写明为什么可以互相看见",
                    )
                )
            continue

        # 正向跨层：只约束归属（通用内核不得依赖领域包）
        if src_meta.get("owner") == "core" and dst_meta.get("owner") == "domain":
            findings.append(
                Finding(
                    "R-OWNER-DIR",
                    edge.key,
                    f"通用内核 {book.render(edge.src)} 依赖领域包 "
                    f"{book.render(edge.dst)}（{edge.site}）：内核不得反向依赖领域包",
                )
            )
    return findings


def apply_baseline(
    violations: list[Finding],
    book: LayerBook,
    baseline: dict,
) -> tuple[list[Finding], list[dict], list[Finding]]:
    """把规则违规按基线分流。

    返回 (未登记的新违规, 已登记的存续违规, 失效的基线条目)。

    基线语义（a3 原文「挂账项数量作为基线，不得新增」）：
      * 基线只登记**违规**边，不登记全部依赖边。违规清单必须逐条给出
        disposition（this-release 本期修复 / deferred 挂账+期限）。
      * 基线里有、实测仍违规 → 放行但计入存续违规（报告里必须看得见）。
      * 实测违规、基线没有 → R-BASELINE-NEW，失败。
      * 基线有、实测已不违规 → R-BASELINE-STALE，失败（要求收口基线，
        否则基线会变成永久豁免并掩盖新违规）。
    """
    entries = {e["edge"]: e for e in baseline.get("entries", [])}
    fresh: list[Finding] = []
    carried: list[dict] = []
    for violation in violations:
        entry = entries.get(violation.edge)
        if entry is None:
            fresh.append(
                Finding(
                    "R-BASELINE-NEW",
                    violation.edge,
                    f"{violation.detail}；且基线里没有这条（新增即失败）",
                )
            )
        else:
            carried.append(
                {
                    "edge": violation.edge,
                    "rule": violation.rule,
                    "disposition": entry.get("disposition", "deferred"),
                    "owner": entry.get("owner", ""),
                    "deadline": entry.get("deadline", ""),
                    "note": entry.get("note", ""),
                    "detail": violation.detail,
                }
            )

    violated = {v.edge for v in violations}
    stale: list[Finding] = []
    for key in sorted(entries):
        if key not in violated:
            stale.append(
                Finding(
                    "R-BASELINE-STALE",
                    key,
                    "基线登记仍在，但实测已不违规：请从基线删除并记账，"
                    "否则基线会被当成永久豁免",
                )
            )

    # 契约登记但代码里已无这条同层边
    normal_keys = {e.key for e in []}  # 占位，保持返回值形状稳定
    del normal_keys
    return fresh, carried, stale


def find_stale_contract(edges: list[Edge], book: LayerBook) -> list[Finding]:
    seen = {e.key for e in edges if e.kind in JUDGED_KINDS}
    return [
        Finding(
            "R-CONTRACT-STALE",
            key,
            "sameLayerContract 登记仍在，但代码里已无这条同层边：请删掉契约条目",
        )
        for key in sorted(book.contract - seen)
    ]


def load_baseline(path: Path) -> dict:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        return {"version": 1, "entries": []}
    except json.JSONDecodeError as exc:
        raise SystemExit(f"[arch_dep_check] 基线不是合法 JSON: {path}: {exc}") from None


# --------------------------------------------------------------------------
# 入口
# --------------------------------------------------------------------------


def main(argv: list[str] | None = None) -> int:
    global JUDGED_KINDS
    parser = argparse.ArgumentParser(description="F4 依赖方向静态检查")
    parser.add_argument("--root", default=str(REPO_ROOT), help="仓库根（负控/CI 用）")
    parser.add_argument("--layers", default=DEFAULT_LAYERS, help="分层数据文件")
    parser.add_argument("--baseline", default=DEFAULT_BASELINE, help="违规基线文件")
    parser.add_argument("--json", action="store_true", help="机器可读输出")
    parser.add_argument(
        "--update-baseline",
        action="store_true",
        help="按当前实测重写基线（保留人工 disposition 字段）",
    )
    parser.add_argument(
        "--strict-dev",
        action="store_true",
        help="把 dev/build 边也纳入判定（默认关闭：F1 口径 dev-dep 不判违规）",
    )
    args = parser.parse_args(argv)

    root = Path(args.root).resolve()
    layers_path = (root / args.layers).resolve()
    baseline_path = (root / args.baseline).resolve()

    if args.strict_dev:
        JUDGED_KINDS = (KIND_NORMAL, KIND_DEV, KIND_BUILD)

    layers = load_layers(layers_path)
    book = LayerBook(layers)
    members, crate_edges = collect_crate_edges(root)
    py_edges = collect_python_edges(root, layers["pythonModules"])
    edges = crate_edges + py_edges

    baseline = load_baseline(baseline_path)
    baseline_edges = {e["edge"] for e in baseline.get("entries", [])}

    violations = find_violations(edges, book)
    fresh, carried, stale_baseline = apply_baseline(violations, book, baseline)
    stale_contract = find_stale_contract(edges, book)
    findings = fresh + stale_baseline + stale_contract

    by_kind: dict[str, int] = {}
    for edge in edges:
        by_kind[edge.kind] = by_kind.get(edge.kind, 0) + 1
    judged = [e for e in edges if e.kind in JUDGED_KINDS]
    same_layer = [
        e
        for e in judged
        if _same_layer(e, book)  # 未登记包返回 False：它已由 R-UNKNOWN-CRATE 报出
    ]

    if args.update_baseline:
        existing = {e["edge"]: e for e in baseline.get("entries", [])}
        entries = []
        for violation in sorted(violations, key=lambda f: f.edge):
            prev = existing.get(violation.edge, {})
            entries.append(
                {
                    "edge": violation.edge,
                    "rule": violation.rule,
                    "disposition": prev.get("disposition", "deferred"),
                    "owner": prev.get("owner", ""),
                    "deadline": prev.get("deadline", ""),
                    "note": prev.get("note", ""),
                }
            )
        out = {
            "version": baseline.get("version", 1),
            "note": baseline.get("note", ""),
            "entries": entries,
        }
        baseline_path.parent.mkdir(parents=True, exist_ok=True)
        baseline_path.write_text(
            json.dumps(out, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
        )
        print(f"[arch_dep_check] 基线已重写：{baseline_path}（{len(entries)} 条违规）")
        print("  注意：disposition/owner/deadline/note 需要人工补齐（默认 deferred 且无期限会被 03 表挑出来）")
        return 0

    payload = {
        "ok": not findings,
        "repoRoot": str(root),
        "packages": len(members),
        "pythonModules": len(layers["pythonModules"]),
        "edges": {
            "total": len(edges),
            "crate": len(crate_edges),
            "python": len(py_edges),
            "byKind": by_kind,
            "judged": len(judged),
        },
        "sameLayerEdges": len(same_layer),
        "contractEntries": len(book.contract),
        "baselineEntries": len(baseline_edges),
        "violations": [v.as_dict() for v in violations],
        "carried": carried,
        "findings": [f.as_dict() for f in findings],
        "summary": {
            "ruleViolations": len(violations),
            "carriedOver": len(carried),
            "newViolations": len(fresh),
            "staleBaseline": len(stale_baseline),
            "staleContract": len(stale_contract),
        },
    }

    if args.json:
        json.dump(payload, sys.stdout, ensure_ascii=False, indent=2, sort_keys=True)
        sys.stdout.write("\n")
        return 0 if not findings else 1

    print(
        f"packages={len(members)}  crate-edges={len(crate_edges)}  py-edges={len(py_edges)}  "
        f"byKind={by_kind}  judged={len(judged)}"
    )
    print(
        f"same-layer={len(same_layer)}  contract={len(book.contract)}  baseline={len(baseline_edges)}"
    )
    print(
        f"rule-violations={len(violations)}  carried={len(carried)}  "
        f"new={len(fresh)}  stale-baseline={len(stale_baseline)}  stale-contract={len(stale_contract)}"
    )
    if carried:
        print("已登记（挂账/本期修复，放行但必须可见）：")
        for item in sorted(carried, key=lambda x: x["edge"]):
            tail = f" 期限 {item['deadline']}" if item["deadline"] else " 无期限"
            print(f"  [{item['rule']}/{item['disposition']}] {item['edge']}{tail}")
    if not findings:
        print("OK  依赖方向检查通过：无新增违规、无基线漂移、同层边全部签约")
    else:
        print(f"FAIL  发现 {len(findings)} 项：")
        for finding in findings:
            print(f"  [{finding.rule}] {finding.edge}")
            print(f"      {finding.detail}")
    return 0 if not findings else 1


if __name__ == "__main__":
    sys.exit(main())
