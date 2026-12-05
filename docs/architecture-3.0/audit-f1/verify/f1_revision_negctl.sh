#!/usr/bin/env bash
# F1 修订探针的变异负控：逐条把某处修订改坏，确认探针变红；原样拷回后必须全绿。
set -u
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK=/tmp/f1neg

mk(){ rm -rf "$WORK"; mkdir -p "$WORK"; cp "$SRC"/*.md "$WORK/"; }
run(){ python3 "$SRC/verify/f1_revision_probe.py" "$1" >/tmp/neg.log 2>&1; echo $?; }

# mut <file> <old>            -> 删除以 old 开头的整行
# mut <file> <old> <new>      -> 替换第一次出现
mut(){
  python3 - "$@" <<'PY'
import sys
p, old = sys.argv[1], sys.argv[2]
s = open(p, encoding='utf-8').read()
if len(sys.argv) == 3:
    out = [l for l in s.splitlines(keepends=True) if not l.startswith(old)]
    assert len(out) < len(s.splitlines()), f"NOT FOUND ROW: {old!r}"
    open(p, 'w', encoding='utf-8').write("".join(out))
else:
    new = sys.argv[3]
    assert old in s, f"NOT FOUND: {old!r} in {p}"
    open(p, 'w', encoding='utf-8').write(s.replace(old, new, 1))
PY
}

case_one(){ # name file old [new]
  mk
  if mut "$WORK/$2" "$3" ${4:+"$4"}; then :; else echo "$1: MUTATION FAILED"; return; fi
  local code; code=$(run "$WORK")
  printf "%-5s 改坏 -> exit=%s  %s\n" "$1" "$code" \
    "$([ "$code" = 1 ] && echo 'RED ✓ 判据有判别力' || echo 'GREEN ✗ 探针无效')"
}

case_one D-1 01-module-inventory.md '> **`tls_inspect` 的 0 不是孤儿**' '> **`tls_inspect` 的 0 是孤儿：manifest 指向不存在的能力**'
case_one D-2 01-module-inventory.md '| 2（:181） | 1 |' '| 1（:181） | 1 |'
case_one D-3 04-dependency-graph.md '| ~~V-12~~' '| V-12 | `/api/tool-runs` 集合语义不匹配 | 见 a3 §4.1 | 中 | 前端改调 |'
case_one D-4 04-dependency-graph.md '| ④ **宿主依赖型路径（有意设计，需显式裁决）**'
case_one D-5 04-dependency-graph.md '**真反向仅 1 处**' '**等 4 处**'
case_one D-6 01-module-inventory.md '**可导航页面 36 个**' '**可导航叶子路由 37 个**'
case_one D-7 05-baseline-metrics-plan.md '005_tool_contract.sql:34-65' '005_tool_contract.sql:34-77'
case_one D-8 02-rust-python-division.md '| 宿主机 `/usr/bin/*` | **21** | 20 |' '| 宿主机 `/usr/bin/*` | **11** | 20 |'
case_one D-9 00-index.md '| `01-module-inventory.md` | 129 行 |' '| `01-module-inventory.md` | 130 行 |'

mk
printf "%-5s 原样   -> exit=%s\n" ALL "$(run "$WORK")"
