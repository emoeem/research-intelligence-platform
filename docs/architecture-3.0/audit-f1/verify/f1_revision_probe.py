#!/usr/bin/env python3
"""F1 修订探针：逐条校验产品裁决 D-1..D-9 是否真的改掉了（只读，不改文档）。

用法：
    python3 docs/architecture-3.0/audit-f1/verify/f1_revision_probe.py [DOCS_DIR]

退出码 0 = 全通过；1 = 至少一条不通过（会打印 FAIL 行）。

设计原则：
1. 每条判据都绑定一个**能被改坏的最小字符串**，不是"文件存在就算过"。
2. 判据尽量按「行」而不是按「全文 contains」写，避免撤回行本身把断言喂绿
   （例如 D-3 要求「撤回」与「判定成立」不能同时出现）。
3. 与 f1_acceptance_probe.py 不共享任何代码，避免同源同错。
"""
import os
import re
import sys

DOCS = sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FAILS = []
OKS = []


def read(name):
    p = os.path.join(DOCS, name)
    with open(p, encoding="utf-8") as f:
        return f.read()


def lines(name):
    return read(name).splitlines()


def ok(label, detail=""):
    OKS.append((label, detail))


def bad(label, detail):
    FAILS.append((label, detail))


def check(label, cond, detail=""):
    (ok if cond else bad)(label, detail)


# ---------- D-1：tls_inspect 不再是"孤儿" ----------
a1 = lines("01-module-inventory.md")
live_orphan = [
    f"L{i}: {l.strip()[:110]}"
    for i, l in enumerate(a1, 1)
    # 只抓"成立式"表述，撤回说明里出现的"不是孤儿"/"已撤回"不算
    if "孤儿" in l and "不是孤儿" not in l and "已撤回" not in l
    and "撤回原因" not in l and "原稿" not in l
]
check("D-1 a1 无「孤儿」成立式表述", not live_orphan, " | ".join(live_orphan))
check(
    "D-1 a1 明确 tls_inspect 的 manifest 引用",
    any("tls_inspect" in l and "manifest" in l and "不是孤儿" in l for l in a1),
    "",
)
check(
    "D-1 a1 给出 CAPABILITIES 为空是能力声明问题",
    any("CAPABILITIES" in l and "tls_inspect" in l for l in a1),
    "",
)

# ---------- D-2：capability 数列拆两列且取值正确 ----------
cap_col = [i for i, l in enumerate(a1) if l.startswith("|") and "CAPABILITIES 声明数" in l]
check("D-2 a1 表头含「CAPABILITIES 声明数」列", len(cap_col) == 1, f"命中 {len(cap_col)} 行")
check(
    "D-2 a1 表头含「被 manifest 引用数」列",
    any(l.startswith("|") and "被 manifest 引用数" in l for l in a1),
    "",
)
expect = {
    "catalog_worker.py": ("2", "1"),
    "embedding_worker.py": ("5", "1"),
    "evaluation_worker.py": ("3", "1"),
    "extension_audit_worker.py": ("1", "1"),
    "parsing_worker.py": ("4", "1"),
    "stix_decoder_worker.py": ("0", "1"),
    "stix_interop_worker.py": ("2", "1"),
    "tls_inspect_worker.py": ("0", "1"),
}
for fname, (n, ref) in expect.items():
    row = [l for l in a1 if fname in l]
    hit = bool(row) and re.search(r"\|\s*%s（" % n, row[0]) and re.search(r"\|\s*%s(\s|（|\|)" % ref, row[0])
    check(f"D-2 a1 {fname} = 声明 {n} / 引用 {ref}", bool(hit), row[0].strip()[:140] if row else "行缺失")
check(
    "D-2 a1 表下注明取值命令",
    any("CAPABILITIES 声明数：" in l and "ast" in l for l in a1)
    and any("被 manifest 引用数：" in l and "worker_name" in l for l in a1),
    "",
)

# ---------- D-3：V-12 撤回 + a3 那行改判 ✅ ----------
a3 = read("03-web-entry-map.md")
a4 = read("04-dependency-graph.md")
check("D-3 a4 保留 V-12 撤回痕迹", "~~V-12~~" in a4 and "撤回" in a4, "")
v12_live = [
    l.strip()[:120]
    for l in a4.splitlines()
    if re.match(r"\|\s*V-12\s*\|", l)
]
check("D-3 a4 违规总表无「未被划掉的 V-12 行」", not v12_live, " | ".join(v12_live))
check(
    "D-3 a3 的 /api/tool-runs 行已改判",
    any("`/api/tool-runs`" in l and "✅" in l and "9586" in l for l in a3.splitlines()),
    "",
)
# 只允许"原判/原稿/撤回"语境里出现旧结论；不带这些词的行出现即视为没改
a3_live = [
    f"L{i}: {l.strip()[:110]}"
    for i, l in enumerate(a3.splitlines(), 1)
    if ("语义不匹配" in l or "这是真缺陷" in l)
    and not any(k in l for k in ("原判", "原稿", "撤回", "误判"))
]
check("D-3 a3 不再以现结论口吻断言「语义不匹配/真缺陷」", not a3_live, " | ".join(a3_live))

# ---------- D-4：V-10 三类分法，frida 不再当证据 ----------
a2 = read("02-rust-python-division.md")
v10_keys = ("运行时字段污染", "仓库内 target/", "provenance", "宿主依赖型路径")
v10_rows = [l for l in a4.splitlines() if re.match(r"^\|\s*[①②③④]", l)]
check("D-4 a4 有 V-10 三类分法表（四类齐全）", "6.1 V-10 的三类分法" in a4 and len(v10_rows) == 4,
      f"命中 {len(v10_rows)} 行")
check("D-4 V-10 四类各有明确判定词", all(any(k in l for l in v10_rows) for k in v10_keys),
      "缺: " + ",".join(k for k in v10_keys if not any(k in l for l in v10_rows)))
check("D-4 ①类标为必修", any("①" in l and "必修" in l for l in v10_rows), "")
a2_dirty = [
    f"L{i}: {l.strip()[:110]}"
    for i, l in enumerate(a2.splitlines(), 1)
    if "frida" in l and not any(k in l for k in ("在任何 manifest 里都不是 binary", "原清单", "脏行"))
]
check("D-4 a2 不再把 frida 列进 native_rust binary 清单", not a2_dirty, " | ".join(a2_dirty))

# ---------- D-5：V-05 真反向 1 处 + V-02 二选一（选了降级） ----------
check(
    "D-5 a4 V-05 写明真反向仅 1 处",
    any("V-05" in l and "真反向仅 1 处" in l for l in a4.splitlines()),
    "",
)
a4_v05 = [
    f"L{i}: {l.strip()[:110]}"
    for i, l in enumerate(a4.splitlines(), 1)
    if "等 4 处" in l and "原写" not in l
]
check("D-5 a4 不再以现结论口吻写「等 4 处」", not a4_v05, " | ".join(a4_v05))
check(
    "D-5 a4 V-02 已有单一结论（降为 O-02 并给判据）",
    "观察项 O-02" in a4 and "4.0 为什么不是违规" in a4,
    "",
)
v02_live = [l.strip()[:120] for l in a4.splitlines() if re.match(r"\|\s*\*?\*?V-02\*?\*?\s*\|", l)]
check("D-5 a4 违规总表无「未划掉的 V-02 行」", not v02_live, " | ".join(v02_live))

# ---------- D-6：路由数统一 36 ----------
bad37 = []
for nm, txt in (("01-module-inventory.md", read("01-module-inventory.md")), ("03-web-entry-map.md", a3)):
    for i, l in enumerate(txt.splitlines(), 1):
        # 允许在"口径修正/原稿把 38-1=37"这类说明里出现 37
        if "37" in l and not any(k in l for k in ("原稿", "原判", "原数", "多算", "口径修正", "撤回")):
            if re.search(r"(可导航[^|]{0,10}37|37\s*个可导航|37\s*个叶子|37\s*个路由)", l):
                bad37.append(f"{nm}:{i}: {l.strip()[:110]}")
check("D-6 a1/a3 无「37 个可导航/叶子/路由」", not bad37, " | ".join(bad37))
check("D-6 a1 写明可导航 36", "可导航页面 36 个" in read("01-module-inventory.md"), "")
check("D-6 a3 写明可导航 36", "36 个可导航页面" in a3, "")

# ---------- D-7：a5 行号 34-65 ----------
a5 = read("05-baseline-metrics-plan.md")
check("D-7 a5 用 34-65", a5.count("005_tool_contract.sql:34-65") == 2, f"命中 {a5.count('005_tool_contract.sql:34-65')} 次")
check("D-7 a5 无 34-77", "34-77" not in a5, "")

# ---------- D-8：a2 §3.3 分布 21/3/4/1 ----------
check("D-8 a2 /usr/bin 21 个 manifest", "| 宿主机 `/usr/bin/*` | **21** | 20 |" in a2, "")
check("D-8 a2 target 3 个", "| 仓库内 `target/{debug,release}/` | **3** | 3 |" in a2, "")
check("D-8 a2 host-wrappers 4 个", "| `tools/host-wrappers/*.sh` | **4** | 4 |" in a2, "")
check("D-8 a2 仓库外 1 个 rp-wsw-browser", "| 仓库外绝对路径 `/home/emo/rt3-target/release/` | **1** | 1 |" in a2, "")
check("D-8 a2 说明 7z 共用导致 28 唯一", "28" in a2 and "7z" in a2 and "共用" in a2, "")

# ---------- D-9：索引文件存在且行数自洽 ----------
idx_path = os.path.join(DOCS, "00-index.md")
check("D-9 索引落成真实文件 00-index.md", os.path.exists(idx_path), idx_path)
if os.path.exists(idx_path):
    idx = open(idx_path, encoding="utf-8").read()
    check("D-9 索引不再写死 a1「130 行/114 行」", "130 行" not in idx and "114 行" not in idx, "")
    actual = {n: sum(1 for _ in open(os.path.join(DOCS, n), encoding="utf-8")) for n in
              ("01-module-inventory.md", "02-rust-python-division.md", "03-web-entry-map.md",
               "04-dependency-graph.md", "05-baseline-metrics-plan.md", "06-history-retrieval.md")}
    stale = []
    # 索引里的行数必须以 wc -l 为准：逐个核对
    for name, n in actual.items():
        pat = re.search(re.escape(name) + r"[^\n]*?(\d+)\s*行", idx)
        if pat and int(pat.group(1)) != n:
            stale.append(f"{name}: 索引 {pat.group(1)} / 实际 {n}")
    check("D-9 索引行数与磁盘一致", not stale, " | ".join(stale))

print()
for label, detail in OKS:
    print(f"OK   {label}")
for label, detail in FAILS:
    print(f"FAIL {label}")
    if detail:
        print(f"     {detail}")

print()
print(f"=== {len(OKS)} passed, {len(FAILS)} failed ===")
sys.exit(0 if not FAILS else 1)
