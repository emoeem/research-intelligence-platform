#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F6 三条硬门禁统一编排器（不实现任何检查逻辑，只串接 F2/F4 的既有检查器）。

三条门禁（REQ-2026-001-06，任一不通过不允许合并）：
  门禁① 模块间接口契约测试 —— 复用 F2 的 `cargo run -p knowledge-contracts --bin check_contracts`。
  门禁② 依赖方向静态检查 —— 复用 F4 的 `scripts/arch_dep_check.py`。
  门禁③ 单模块可独立构建与独立测试 —— 对指定的 L1/L2 模块逐 `cargo build/test -p <crate>`。
  门禁④ 命名规范（ADR-001）—— `scripts/naming_check.py`：crate/bin/manifest 三层命名。

设计原则（F6 不重写检查器）：
  * 本脚本只做「调用 → 收集退出码 → 透传定位信息 → 汇总退出码」，检查语义完全
    由上游检查器承担。上游定位信息（file:line / 契约条目 / 违规边）原样透传，
    满足 F6 验收 a4「失败信息能定位，不是只报『检查失败』」。
  * 全部依赖已由 workspace 锁定（cargo --offline / vendored），无新依赖。

用法：
    python3 scripts/verify_gates.py                 # 人读，退出码 0/1/2
    python3 scripts/verify_gates.py --json          # 机器读
    python3 scripts/verify_gates.py --gate 2        # 只跑门禁②
    python3 scripts/verify_gates.py --gate 4        # 只跑门禁④（命名规范）
    python3 scripts/verify_gates.py --modules knowledge-contracts tool-registry  # 门禁③覆盖模块
    python3 scripts/verify_gates.py --target-dir /path/to/target  # 共享编译缓存

退出码：0 = 三道门禁全通过；1 = 至少一道门禁失败；2 = 编排器自身错误（缺文件/参数）。
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from dataclasses import dataclass, field
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

# 门禁③默认覆盖：一个 L1（knowledge-contracts 纯契约）+ 一个 L2（tool-registry 注册表）。
DEFAULT_MODULES: tuple[str, ...] = ("knowledge-contracts", "tool-registry")

# 门禁③覆盖 L1/L2 模块（layers.json 的 layer ∈ {1,2}）。默认值即验收 a3 的 2 个实测。
ALL_L1_L2: tuple[str, ...] = (
    "knowledge-contracts",  # L1 十模块接口契约
    "intel-db",             # L1 情报仓储 + 编排（V-01 待拆）
    "quality-engine",       # L1 质量评估
    "resource-engine",      # L1 资源候选
    "audit-engine",         # L1 审计事件
    "tool-engine",          # L2 工具执行引擎
    "tool-registry",        # L2 工具注册表
    "plugin-registry",      # L2 插件注册表
    "plugin-runtime",       # L2 插件运行时
    "runtime-gateway",      # L2 Runtime 网关
    "context-broker",       # L2 上下文装配
    "search-engine",        # L2 检索索引
    "unified-search",       # L2 统一检索面
    "document-router",      # L2 文档路由
    "report-engine",        # L2 报告生成
    "research-engine",      # L2 研究能力（V-08 mock）
    "verification-engine",  # L2 验证与回放
)


@dataclass
class GateResult:
    gate: int
    name: str
    ok: bool
    exit_code: int
    output: str = ""
    findings: list[str] = field(default_factory=list)  # 定位信息（file:line / 契约条目 / 违规边）


def run(cmd: list[str], cwd: Path, env: dict) -> tuple[int, str]:
    """运行命令，返回 (退出码, 合并输出)。stdout 与 stderr 都捕获，定位信息常在 stderr。"""
    try:
        proc = subprocess.run(
            cmd,
            cwd=cwd,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=1800,
        )
        return proc.returncode, proc.stdout
    except FileNotFoundError as e:
        return 2, f"编排器错误：命令不存在 {cmd[0]}（{e}）"
    except subprocess.TimeoutExpired:
        return 2, f"编排器错误：命令超时 {' '.join(cmd)}"


def gate_contracts(cwd: Path, env: dict) -> GateResult:
    """门禁①：契约测试。cargo run -p knowledge-contracts --bin check_contracts。"""
    cmd = [
        "cargo", "run", "-p", "knowledge-contracts",
        "--bin", "check_contracts", "--offline",
    ]
    code, out = run(cmd, cwd, env)
    findings = [l for l in out.splitlines() if l.strip() and not l.startswith("   Compiling") and not l.startswith("    Finished") and not l.startswith("     Running")]
    return GateResult(1, "接口契约测试", code == 0, code, out, findings)


def gate_dep_direction(cwd: Path, env: dict) -> GateResult:
    """门禁②：依赖方向静态检查。scripts/arch_dep_check.py（F4）。"""
    script = cwd / "scripts" / "arch_dep_check.py"
    if not script.exists():
        return GateResult(2, "依赖方向静态检查", False, 2, "", ["scripts/arch_dep_check.py 缺失（F4 交付物未合入）"])
    code, out = run(["python3", str(script)], cwd, env)
    findings = [l for l in out.splitlines() if l.strip() and (l.startswith("[") or "FAIL" in l or "->" in l)]
    return GateResult(2, "依赖方向静态检查", code == 0, code, out, findings)


def gate_naming(cwd: Path, env: dict) -> GateResult:
    """门禁④：命名规范（ADR-001）。scripts/naming_check.py。"""
    script = cwd / "scripts" / "naming_check.py"
    if not script.exists():
        return GateResult(4, "命名规范", False, 2, "", ["scripts/naming_check.py 缺失（ADR-001 落地项 2）"])
    code, out = run(["python3", str(script)], cwd, env)
    findings = [l.strip() for l in out.splitlines() if l.strip().startswith("[")]
    return GateResult(4, "命名规范", code == 0, code, out, findings)


def gate_independent_build(cwd: Path, env: dict, modules: tuple[str, ...]) -> GateResult:
    """门禁③：单模块可独立构建与独立测试。逐模块 build + test。"""
    failures: list[str] = []
    lines: list[str] = []
    ok_all = True
    for m in modules:
        bcmd = ["cargo", "build", "-p", m, "--offline"]
        bcode, bout = run(bcmd, cwd, env)
        lines.append(f"$ {' '.join(bcmd)}  -> exit {bcode}")
        if bcode != 0:
            ok_all = False
            failures.append(f"[{m}] build 失败：{bout.strip().splitlines()[-1] if bout.strip() else '无输出'}")
            lines.append(bout)
            continue
        tcmd = ["cargo", "test", "-p", m, "--offline"]
        tcode, tout = run(tcmd, cwd, env)
        lines.append(f"$ {' '.join(tcmd)}  -> exit {tcode}")
        if tcode != 0:
            ok_all = False
            failures.append(f"[{m}] test 失败：{tout.strip().splitlines()[-1] if tout.strip() else '无输出'}")
            lines.append(tout)
    return GateResult(3, "单模块独立构建与测试", ok_all, 0 if ok_all else 1, "\n".join(lines), failures)


def main() -> int:
    ap = argparse.ArgumentParser(description="F6 硬门禁统一编排器（契约/依赖方向/独立构建/命名规范）")
    ap.add_argument("--json", action="store_true", help="机器可读输出")
    ap.add_argument("--gate", type=int, choices=[1, 2, 3, 4], help="只跑指定门禁（默认全部）")
    ap.add_argument("--modules", nargs="+", default=list(DEFAULT_MODULES), help="门禁③覆盖的模块（默认 L1+L2 各一）")
    ap.add_argument("--target-dir", default=os.environ.get("CARGO_TARGET_DIR", ""), help="共享编译缓存目录")
    args = ap.parse_args()

    env = dict(os.environ)
    if args.target_dir:
        env["CARGO_TARGET_DIR"] = args.target_dir
    env.setdefault("CARGO_TARGET_DIR", str(REPO_ROOT / "target"))

    gates = {
        1: lambda: gate_contracts(REPO_ROOT, env),
        2: lambda: gate_dep_direction(REPO_ROOT, env),
        3: lambda: gate_independent_build(REPO_ROOT, env, tuple(args.modules)),
        4: lambda: gate_naming(REPO_ROOT, env),
    }

    selected = [args.gate] if args.gate else [1, 2, 3, 4]
    results: list[GateResult] = []
    for g in selected:
        results.append(gates[g]())

    all_ok = all(r.ok for r in results)
    exit_code = 0 if all_ok else 1

    if args.json:
        payload = {
            "ok": all_ok,
            "gates": [
                {
                    "gate": r.gate,
                    "name": r.name,
                    "ok": r.ok,
                    "exitCode": r.exit_code,
                    "findings": r.findings,
                }
                for r in results
            ],
        }
        print(json.dumps(payload, ensure_ascii=False, indent=2))
        return exit_code

    for r in results:
        marker = "PASS" if r.ok else "FAIL"
        print(f"[{marker}] 门禁{r.gate} {r.name}（exit {r.exit_code}）")
        if not r.ok:
            for f in r.findings[:40]:
                print(f"    {f}")
    if all_ok:
        print(f"verify_gates: OK —— {len(results)} 道门禁全部通过")
    else:
        print("verify_gates: FAIL —— 至少一道门禁失败（详见上方定位信息）")
    return exit_code


if __name__ == "__main__":
    sys.exit(main())
