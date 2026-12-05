#!/usr/bin/env python3
"""F1 独立复核探针：与 F1 取证脚本不同的方法重算关键数字。
用途：a6 非作者评审的**前置自证**，不是评审本身。
运行：python3 docs/architecture-3.0/audit-f1/verify/independent_verify.py
退出码：0 = 全部通过；1 = 有 FAIL（逐条打印）
"""
import json, os, re, subprocess, sys, glob, sqlite3

F1 = "docs/architecture-3.0/audit-f1"
fails, oks = [], []

def chk(name, got, want):
    (oks if got == want else fails).append(
        f"OK   {name}: {got}" if got == want else f"FAIL {name}: got={got} want={want}")

# 1) workspace 成员数：glob Cargo.toml（不走 cargo metadata）
tomls = glob.glob("crates/*/Cargo.toml") + ["tests/Cargo.toml"]
chk("workspace members (by Cargo.toml)", len([t for t in tomls if os.path.exists(t)]), 29)

# 2) 迁移数
chk("sqlite migrations", len([f for f in os.listdir("migrations") if f.endswith(".sql")]), 34)
chk("pg migrations", len([f for f in os.listdir("migrations_pg") if f.endswith(".sql")]), 25)

# 3) 叶子路由数：遍历 <Routes> 块，跳过 Layout
app = open("web/src/App.tsx").read()
block = app[app.index("<Routes>"):app.index("</Routes>")]
leaf = sum(1 for m in re.finditer(r'<Route\b(.*?)/?>', block, re.S) if "<Layout" not in m.group(1))
chk("leaf routes (excl Layout)", leaf, 37)

# 4) manifest 唯一 id（目录全读）
ids, nfiles = set(), 0
for f in sorted(os.listdir("manifests/tools")):
    p = os.path.join("manifests/tools", f)
    if not os.path.isfile(p) or f.rsplit(".", 1)[-1] not in ("json", "yaml", "yml"):
        continue
    nfiles += 1
    txt = open(p, encoding="utf-8").read()
    m = re.search(r'^id:\s*"?([^\s"]+)"?', txt, re.M) or re.search(r'"id"\s*:\s*"([^"]+)"', txt)
    if m:
        ids.add(m.group(1))
chk("manifest files (json+yaml)", nfiles, 72)
chk("manifest unique ids", len(ids), 51)

# 5) 源码规模：F1 口径 = crates/*/src + tests/*/src
rs = subprocess.run(["bash", "-c", "find crates/*/src tests/src -name '*.rs' 2>/dev/null | wc -l"],
                    capture_output=True, text=True).stdout.strip()
tot = subprocess.run(["bash", "-c", "find crates/*/src tests/src -name '*.rs' 2>/dev/null -exec cat {} + | wc -l"],
                     capture_output=True, text=True).stdout.strip()
chk("rs src file count", int(rs), 310)
chk("rs src total lines", int(tot), 160722)
allrs = subprocess.run(["bash", "-c", "find crates tests -name '*.rs' -not -path '*/target/*' | wc -l"],
                       capture_output=True, text=True).stdout.strip()
chk("rs all file count (incl integration tests)", int(allrs), 448)

# 6) DB 行数（Python sqlite3 只读，不走 sqlite3 CLI）
c = sqlite3.connect("file:migrations/platform.db?mode=ro", uri=True)
for t, want in [("tool_run", 7), ("tool", 22), ("knowledge", 46), ("evidence", 700),
                ("research_task", 42), ("agent_run", 0), ("workflow_run", 0),
                ("artifact", 0), ("skill", 125), ("entity_alias", 1273)]:
    chk(f"db.{t}", c.execute(f"select count(*) from {t}").fetchone()[0], want)

# 7) reconcile 未注册数：自己算集合差（不调 rp-tool）
dbids = {r[0] for r in c.execute("select tool_id from tool")}
chk("reconcile unregistered (independent)", len(ids - dbids), 49)
c.close()

# 8) /api/metrics 是进程内 dict
srv = open("apps/server/rp_server.py").read()
chk("API_METRICS is module-level dict literal", "API_METRICS = {" in srv, True)
chk("record_api_metric has no INSERT",
    "INSERT" not in srv[srv.index("def record_api_metric"):srv.index("def handle_api_metrics")], True)

# 9) V-01：intel-db 正常依赖里的上层引擎数
toml = open("crates/intel-db/Cargo.toml").read()
dep = toml[toml.index("[dependencies]"):]
dep = dep[:dep.index("\n[")] if "\n[" in dep else dep
upper = [e for e in ["tool-engine", "tool-registry", "runtime-gateway", "document-router",
                     "report-engine", "research-engine", "verification-engine"]
         if re.search(rf'^{e}\s*=', dep, re.M)]
chk("V-01 upper-layer deps count", len(upper), 7)

# 10) 无环：三色 DFS（独立于 F1 的 Tarjan 实现）
meta = json.loads(subprocess.run(["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"],
                                 capture_output=True, text=True).stdout)
ws = {p["name"] for p in meta["packages"]}
g = {p["name"]: {d["name"] for d in p["dependencies"] if d["name"] in ws and d["kind"] is None}
     for p in meta["packages"]}
WHITE, GRAY, BLACK = 0, 1, 2
color = {n: WHITE for n in g}
cyc = []

def dfs(u, path):
    color[u] = GRAY
    for v in g.get(u, ()):
        if color[v] == GRAY:
            cyc.append(path + [u, v]); return
        if color[v] == WHITE:
            dfs(v, path + [u])
    color[u] = BLACK

for n in g:
    if color[n] == WHITE:
        dfs(n, [])
chk("real cycles (independent DFS)", len(cyc), 0)

print("\n".join(oks))
if fails:
    print("\n=== FAILURES ==="); print("\n".join(fails)); sys.exit(1)
print(f"\n=== ALL {len(oks)} CHECKS PASSED ===")
