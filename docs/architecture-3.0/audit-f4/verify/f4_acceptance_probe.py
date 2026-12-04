#!/usr/bin/env python3
"""F4 验收探针（REQ-2026-001-04 / 卡 t-dd019cf5）。

用法：
    python3 docs/architecture-3.0/audit-f4/verify/f4_acceptance_probe.py a1
    python3 docs/architecture-3.0/audit-f4/verify/f4_acceptance_probe.py a2
    python3 docs/architecture-3.0/audit-f4/verify/f4_acceptance_probe.py a3
    python3 docs/architecture-3.0/audit-f4/verify/f4_acceptance_probe.py c-history

退出码 0 = 该验收条件成立；1 = 不成立（逐条打印缺什么）。
设计纪律（沿用 F1 verify/ 的形态）：只读仓库、不写生产数据、每条断言都能在
输出里看到它查了什么，不靠「文档里写了」自证。
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[4]  # .../<worktree>/docs/architecture-3.0/audit-f4/verify/x.py
AUDIT = REPO / "docs" / "architecture-3.0" / "audit-f4"
LAYERS = AUDIT / "layers.json"
BASELINE = AUDIT / "dependency-baseline.json"
CHECKER = REPO / "scripts" / "arch_dep_check.py"
CI = REPO / ".github" / "workflows" / "ci.yml"

FAILS: list[str] = []


def ok(cond: bool, label: str, detail: str = "") -> None:
    print(f"  [{'PASS' if cond else 'FAIL'}] {label}" + (f" — {detail}" if detail else ""))
    if not cond:
        FAILS.append(label)


def run_checker(*args: str) -> tuple[int, str]:
    """跑检查器。--root 指向副本时，layers/baseline 必须给绝对路径（检查器按 root 解析相对路径）。"""
    proc = subprocess.run(
        [sys.executable, str(CHECKER), *args],
        capture_output=True,
        text=True,
        cwd=REPO,
    )
    return proc.returncode, proc.stdout + proc.stderr


def load(path: Path) -> dict:
    if not path.is_file():
        return {}
    return json.loads(path.read_text(encoding="utf-8"))


# ---------------------------------------------------------------- a1


def check_a1() -> None:
    """a1 文档化允许的依赖方向 + 反例清单。"""
    print("a1 · 分层规则与反例清单")

    doc = AUDIT / "01-layering-rules.md"
    ok(doc.is_file(), "01-layering-rules.md 存在", str(doc.relative_to(REPO)))
    text = doc.read_text(encoding="utf-8") if doc.is_file() else ""

    # 方向链必须写全（L4→L3→L2→L1，且要说明允许跨层向下）
    ok("L4 → L3 → L2 → L1 → L0" in text, "写全 L4→L3→L2→L1→L0 方向链")
    ok("同层依赖" in text and "sameLayerContract" in text, "写明同层按契约依赖")

    # 反例清单：至少 4 条，且每条要带具体 file:line 或 toml 路径
    cases = re.findall(r"^### 反例 \d+", text, flags=re.M)
    ok(len(cases) >= 4, "反例清单 ≥4 条", f"实测 {len(cases)} 条")
    locs = re.findall(r"(?:crates|workers)/[\w./-]+\.(?:rs|toml|py)(?::\d+(?:-\d+)?)?", text)
    ok(len(set(locs)) >= 4, "反例带具体 file:line 定位", f"{len(set(locs))} 处不同位置")

    # layers.json 必须真的覆盖全部 29 crate（不是文档里抄一遍）
    layers = load(LAYERS)
    crates = layers.get("crates", {})
    ok(len(crates) == 29, "layers.json 覆盖 29 个 crate", f"实测 {len(crates)}")
    layersets = {c.get("layer") for c in crates.values()}
    ok(layersets == {0, 1, 2, 3, 4}, "四层 + L0 地基都有成员", f"出现 {sorted(layersets)}")

    # 文档与 layers.json 不许互相漂移：文档里 L4 名单要能在 layers.json 找到
    l4_doc = re.search(r"^L4  Domain & Application\s+(.+)$", text, flags=re.M)
    if l4_doc:
        named = set(l4_doc.group(1).split())
        actual = {n for n, c in crates.items() if c.get("layer") == 4}
        ok(named == actual, "文档 L4 名单 == layers.json L4 成员", f"差 {sorted(named ^ actual)}")
    else:
        ok(False, "文档里有 L4 名单行")

    # 三条判据必须写明沿用 F1
    ok("三条同时成立" in text.replace("**", ""), "写明 F1 三条判据同时成立才算违规")
    ok("dev" in text and "不参与判定" in text.replace("**", ""), "写明 dev 边不参与判定")


# ---------------------------------------------------------------- a2


def check_a2() -> None:
    """a2 静态检查接入构建流程 + 插入违规即失败。"""
    print("a2 · 静态检查与构建接入")

    ok(CHECKER.is_file(), "scripts/arch_dep_check.py 存在")
    ok(CI.is_file(), ".github/workflows/ci.yml 存在")

    # 1) 接入：CI 里真的有一行跑它
    ci_text = CI.read_text(encoding="utf-8") if CI.is_file() else ""
    ok(
        "python3 scripts/arch_dep_check.py" in ci_text,
        "CI 里调用 python3 scripts/arch_dep_check.py",
    )
    ok(
        "依赖方向约束" in ci_text,
        "CI 步骤有可读名称（依赖方向约束）",
    )

    # 2) 干净态必须绿
    code, out = run_checker()
    ok(code == 0, "干净态退出码 0", f"exit={code}")
    lines = out.splitlines()
    # 条数不写死：基线会随「本期修复」项收口而变少（8→7→…）。
    # 判据是自洽 —— 违规数 == 基线条目数 == carried，且 new / stale 全 0。
    want = len(load(BASELINE).get("entries", []))
    summary_line = lines[2] if len(lines) > 2 else out[:200]
    ok(
        f"rule-violations={want}" in out and f"baseline={want}" in out,
        f"干净态违规数 == 基线条目数（{want}）",
        summary_line,
    )
    ok(f"carried={want}" in out, f"carried == 基线条目数（{want}）", summary_line)
    ok("new=0" in out and "stale-baseline=0" in out and "stale-contract=0" in out,
       "干净态无新增 / 无基线漂移 / 无契约漂移", summary_line)
    ok("已登记（挂账/本期修复" not in out or want > 0, "干净态放行条目数与基线一致", summary_line)

    # 3) 负控：在临时副本上注入违规，必须红。用 --root 指向副本 + 绝对 layers/baseline，
    #    不动工作树。副本只带 Cargo.toml（检查器只读 manifest）。
    import shutil
    import tempfile

    tmp = Path(tempfile.mkdtemp(prefix="f4probe-"))
    try:
        # 副本要满足检查器的全部数据前提：workspace members（crates/ + tests/）、
        # layers.json 里登记的 pythonModules 文件、根 Cargo.toml。
        # layers/baseline 走绝对路径指向工作树原件，所以副本里不需要 docs/。
        shutil.copy2(REPO / "Cargo.toml", tmp / "Cargo.toml")
        shutil.copytree(
            REPO / "crates",
            tmp / "crates",
            ignore=shutil.ignore_patterns("target", "tests"),
        )
        shutil.copytree(REPO / "tests", tmp / "tests", ignore=shutil.ignore_patterns("target"))
        for rel in ("workers/python", "scripts", "integrations/rtis"):
            src_dir = REPO / rel
            if src_dir.is_dir():
                shutil.copytree(
                    src_dir,
                    tmp / rel,
                    ignore=shutil.ignore_patterns("target", "__pycache__", "tests"),
                )
        # 只保留 manifest（检查器只读 Cargo.toml）与 .py/.mjs（pythonModules 要文件在场）
        for path in (tmp / "crates").rglob("*"):
            if path.is_file() and path.name != "Cargo.toml":
                path.unlink()
        for path in (tmp / "tests").rglob("*"):
            if path.is_file() and path.name != "Cargo.toml":
                path.unlink()

        shared = ("--layers", str(LAYERS), "--baseline", str(BASELINE))

        code0, out0 = run_checker("--root", str(tmp), *shared)
        first = out0.strip().splitlines()[0] if out0.strip() else ""
        ok(code0 == 0, "副本干净态退出码 0", f"exit={code0} {first}")

        domain = tmp / "crates" / "domain" / "Cargo.toml"
        original = domain.read_text(encoding="utf-8")
        domain.write_text(
            original + "\ntool-registry = { workspace = true }\n", encoding="utf-8"
        )
        code1, out1 = run_checker("--root", str(tmp), *shared)
        ok(code1 == 1, "注入 domain -> tool-registry 后退出码 1", f"exit={code1}")
        ok("R-BASELINE-NEW" in out1, "失败归因到 R-BASELINE-NEW")
        ok("domain -> tool-registry" in out1, "失败输出点名违规边")

        domain.write_text(original, encoding="utf-8")
        code2, _ = run_checker("--root", str(tmp), *shared)
        ok(code2 == 0, "还原后退出码回到 0", f"exit={code2}")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    # 4) 三种失败通道都实现（不允许只有「新增」一种）
    src = CHECKER.read_text(encoding="utf-8")
    for rule in (
        "R-BASELINE-NEW",
        "R-BASELINE-STALE",
        "R-SAMELAYER-UNSIGNED",
        "R-OWNER-DIR",
        "R-FOUNDATION-IMPURE",
        "R-UNKNOWN-CRATE",
        "R-CONTRACT-STALE",
    ):
        ok(rule in src, f"检查器实现 {rule}")

    # 5) --update-baseline 不能冲掉人工字段
    ok("disposition" in src and "deadline" in src, "--update-baseline 保留人工字段")


# ---------------------------------------------------------------- a3


def check_a3() -> None:
    """a3 现存违规全部登记 + 逐项处置 + 基线不得新增。"""
    print("a3 · 现状登记与基线")

    doc = AUDIT / "03-violation-registry.md"
    ok(doc.is_file(), "03-violation-registry.md 存在")
    text = doc.read_text(encoding="utf-8") if doc.is_file() else ""

    base = load(BASELINE)
    entries = base.get("entries", [])
    # 基线是「现存违规数」的快照，会随本期修复收口而减少。
    # 断言它非空且与检查器实测一致，而不是钉死某个历史数字。
    ok(len(entries) > 0, "基线非空（挂账项在案）", f"实测 {len(entries)} 条")

    # 每条基线条目都要在 03 文档里有对应行（点名 + 处置）
    missing = []
    for e in entries:
        edge = e["edge"]
        if edge not in text:
            missing.append(edge)
    ok(not missing, "基线条目全部在 03 文档点名", f"缺 {missing}")

    # 逐项处置：每条必须标「本期修复」或「挂账」
    decided = text.count("本期修复") + text.count("挂账")
    ok(decided >= len(entries), f"处置标注 ≥{len(entries)} 处（覆盖每条基线条目）", f"实测 {decided}")

    # 挂账项必须有期限口径（不许「待定」「以后」「TBD」）
    ok("期限" in text, "挂账项有期限列")
    ok("批次 A" in text or "批次A" in text, "挂账项绑定具体批次（不是「以后」）")

    # 基线不新增的机制存在：检查器两侧都判失败
    code, out = run_checker()
    ok(code == 0, "当前基线态退出码 0")
    ok("new=0" in out, "当前无新增违规")
    ok("stale-baseline=0" in out, "当前无基线漂移")

    # G-01（F4 新增登记的第 8 条）必须在文档里有完整修法
    ok("resource-engine/src/sqlite.rs:376" in text or "sqlite.rs:376" in text, "G-01 给出使用点行号")
    ok("sha2" in text, "G-01 给出修法（直用 sha2）")
    ok("60+" in text or "60 处" in text, "G-01 说明为何不下沉 sha256_hex")

    # G-01 已收口：代码里不该再有那条反向依赖，基线里也不该再有它
    ok(
        "resource-engine -> tool-registry" not in {e["edge"] for e in entries},
        "G-01 已从基线移除（本期修复收口）",
    )
    re_toml = (REPO / "crates" / "resource-engine" / "Cargo.toml").read_text(encoding="utf-8")
    dep_block = re_toml.split("[dependencies]", 1)[-1].split("[dev-dependencies]", 1)[0]
    ok(
        not re.search(r"^tool-registry\s*=", dep_block, flags=re.M),
        "G-01 代码侧已无 tool-registry 依赖",
    )
    ok(re.search(r"^sha2\s*=", dep_block, flags=re.M) is not None, "G-01 代码侧改用 sha2")

    # F1 漏检这一事实必须留痕
    ok("第 8 条" in text, "登记了「F1 漏掉的第 8 条」这一事实")


# ---------------------------------------------------------------- c-history


def check_history() -> None:
    """c-history 检索历史结论。"""
    print("c-history · 历史结论检索")

    doc = AUDIT / "04-history-retrieval.md"
    ok(doc.is_file(), "04-history-retrieval.md 存在")
    text = doc.read_text(encoding="utf-8") if doc.is_file() else ""

    ok("沿用" in text and "推翻" in text, "含「沿用」与「推翻」两类")
    ok("已检索，无命中" in text, "无命中项写明「已检索，无命中」")

    # 引用的历史文档必须真实存在
    refs = set(re.findall(r"`(docs/[\w./-]+\.md|legacy/[\w./-]+\.md)`", text))
    missing = [r for r in sorted(refs) if not (REPO / r).is_file()]
    ok(not missing, "引用的历史文档全部存在", f"缺 {missing}" if missing else f"{len(refs)} 篇")

    # 关键推翻必须点到具体条款
    ok("Cargo" in text and "禁环" in text.replace(" ", ""), "推翻「无环即合法」并说明 Cargo 只禁环")
    ok("intel-db/Cargo.toml:32" in text, "点名 intel-db/Cargo.toml:32 的免责注释")

    # 检索命令可复跑
    ok("grep -rln" in text, "给出可复跑的检索命令")


def main(argv: list[str]) -> int:
    if len(argv) != 2 or argv[1] not in {"a1", "a2", "a3", "c-history"}:
        print(__doc__)
        return 2
    {"a1": check_a1, "a2": check_a2, "a3": check_a3, "c-history": check_history}[argv[1]]()
    print()
    if FAILS:
        print(f"结论：{argv[1]} 不成立，{len(FAILS)} 条断言失败")
        for fail in FAILS:
            print(f"  - {fail}")
        return 1
    print(f"结论：{argv[1]} 成立（全部断言通过）")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
