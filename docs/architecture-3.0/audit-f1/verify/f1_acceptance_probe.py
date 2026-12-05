#!/usr/bin/env python3
"""F1 验收探针（产品侧独立实现，不复用作者 verify/independent_verify.py）

用法: python3 verify/f1_acceptance_probe.py <check-id>
退出码: 0 = 通过, 1 = 不通过（打印失败原因）
check-id: a1 a2 a3 a4 a5 a6 c-history

设计原则
- 只读：不写任何文件、不写数据库（sqlite URI 用 ?mode=ro）
- 与作者方法不同源：crate 数用 glob 数 Cargo.toml、路由用 AST 正则解析、DB 用 Python sqlite3
- 每项判据都能真的红：断言的是「值等于期望」，不是「命令能跑」
"""
import glob
import json
import os
import re
import sqlite3
import sys

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "..", ".."))
AUD = os.path.join(REPO, "docs", "architecture-3.0", "audit-f1")
DB = os.path.join(REPO, "migrations", "platform.db")

fails = []


def check(cond, msg):
    if not cond:
        fails.append(msg)


def read(name):
    p = os.path.join(AUD, name)
    if not os.path.isfile(p):
        fails.append(f"缺文件 {name}")
        return ""
    return open(p, encoding="utf-8").read()


def ro_db():
    return sqlite3.connect(f"file:{DB}?mode=ro", uri=True)


# ---------- a1 模块/服务清单 ----------
def c_a1():
    doc = read("01-module-inventory.md")
    tomls = glob.glob(os.path.join(REPO, "crates", "*", "Cargo.toml")) + [
        os.path.join(REPO, "tests", "Cargo.toml")
    ]
    check(len(tomls) == 29, f"cargo package 期望 29，实测 {len(tomls)}")
    # 逐个 package name 必须出现在清单里（用 Cargo.toml 里的 name 字段，不调 cargo）
    names = []
    for t in tomls:
        s = open(t, encoding="utf-8").read()
        m = re.search(r'^name\s*=\s*"([^"]+)"', s, re.M)
        names.append(m.group(1) if m else os.path.basename(os.path.dirname(t)))
    missing = [n for n in names if n not in doc]
    check(not missing, f"清单漏了 {len(missing)} 个 crate: {missing[:5]}")
    workers = sorted(os.path.basename(p) for p in glob.glob(os.path.join(REPO, "workers", "python", "*_worker.py")))
    check(len(workers) == 8, f"python worker 期望 8，实测 {len(workers)}")
    miss_w = [w for w in workers if w not in doc]
    check(not miss_w, f"清单漏了 worker: {miss_w}")
    check(len(doc.splitlines()) >= 100, "a1 文档不足 100 行")
    # 每条必须标注层级
    check(doc.count("L1") + doc.count("L2") + doc.count("L3") + doc.count("L4") >= 20, "层级标注过少")


# ---------- a2 Rust/Python 职责划分 ----------
def _manifests():
    """返回 {id: (runtime_type, worker_name, filename)}，读全量 JSON+YAML，按 id 去重。"""
    import yaml  # noqa
    out = {}
    for p in sorted(glob.glob(os.path.join(REPO, "manifests", "tools", "*"))):
        if p.endswith(".bak") or not p.endswith((".json", ".yaml")):
            continue
        d = json.load(open(p, encoding="utf-8")) if p.endswith(".json") else yaml.safe_load(open(p, encoding="utf-8"))
        rt = d.get("runtime") or {}
        out[d.get("id")] = (rt.get("type", ""), rt.get("worker_name", ""), os.path.basename(p))
    return out


def c_a2():
    doc = read("02-rust-python-division.md")
    check(len(doc.splitlines()) >= 100, "a2 文档不足 100 行")
    man = _manifests()
    check(len(man) == 51, f"manifest 唯一 id 期望 51，实测 {len(man)}")
    # runtime 分布必须是 29 / 20 / 2
    dist = {}
    for v in man.values():
        dist[v[0]] = dist.get(v[0], 0) + 1
    check(dist.get("native_rust") == 29, f"native_rust 期望 29，实测 {dist.get('native_rust')}")
    check(dist.get("python_worker") == 20, f"python_worker 期望 20，实测 {dist.get('python_worker')}")
    check(dist.get("podman_host") == 2, f"podman_host 期望 2，实测 {dist.get('podman_host')}")
    # §3.2 是「Python worker 实体 → capability」映射，应覆盖全部 20 个 python_worker
    pw = [k for k, v in man.items() if v[0] == "python_worker"]
    miss = [k for k in pw if k not in doc]
    check(not miss, f"python_worker capability 漏 {len(miss)} 个: {miss}")
    # rip-cli-worker 承载的 10 个也必须逐个点名（它是共享 shim，F2 要靠它拆 worker_name/capability.id）
    claw = [k for k, v in man.items() if v[1] == "rip-cli-worker"]
    check(len(claw) == 10, f"rip-cli-worker 承载期望 10，实测 {len(claw)}")
    miss2 = [k for k in claw if k not in doc]
    check(not miss2, f"rip-cli-worker 的 capability 漏写 {len(miss2)} 个（共享 shim 必须逐个点名）: {miss2}")
    # native_rust 的 binary 分布（a2 §3.3 声称 11/5/4，实测 21/3/4+1，见 D-8）
    nat = {k: v for k, v in man.items() if v[0] == "native_rust"}
    usrbin = [k for k, v in nat.items() if str(_binary_of(k)).startswith("/usr/bin/")]
    check(len(usrbin) == 21, f"native_rust 指向 /usr/bin 期望 21，实测 {len(usrbin)}")


def _binary_of(mid):
    import yaml  # noqa
    for p in glob.glob(os.path.join(REPO, "manifests", "tools", "*")):
        if p.endswith(".bak") or not p.endswith((".json", ".yaml")):
            continue
        d = json.load(open(p, encoding="utf-8")) if p.endswith(".json") else yaml.safe_load(open(p, encoding="utf-8"))
        if d.get("id") == mid:
            return (d.get("runtime") or {}).get("binary", "")
    return ""


# ---------- a3 Web 入口清单 ----------
def c_a3():
    doc = read("03-web-entry-map.md")
    app = open(os.path.join(REPO, "web", "src", "App.tsx"), encoding="utf-8").read()
    blk = app[app.index("<Routes>"): app.index("</Routes>")]
    tags = re.findall(r"<Route\b[^>]*>", blk, re.S)
    check(len(tags) == 38, f"<Route> 标签期望 38，实测 {len(tags)}")
    nav = [t for t in tags if "<Layout" not in t and 'path="*"' not in t]
    check(len(nav) == 36, f"可导航页面期望 36（38 − Layout − 通配），实测 {len(nav)}")
    check(len(doc.splitlines()) >= 100, "a3 文档不足 100 行")
    # 前后端交叉核对必须有具体数字
    check("/api/" in doc and "ToolDetailPage" in doc, "缺少 API 交叉核对内容")


# ---------- a4 依赖关系图 ----------
def c_a4():
    doc = read("04-dependency-graph.md")
    check(len(doc.splitlines()) >= 200, "a4 文档不足 200 行")
    check("V-01" in doc and "V-12" in doc, "违规总表缺编号")
    # V-01 必须给 file:line
    check("crates/intel-db/Cargo.toml:9-36" in doc, "V-01 缺 file:line 证据")
    check("0 个 SCC 大小 > 1" in doc, "缺环检测结论")
    # 未注册 49 条（独立用 Python 集合差复算，不调 rp-tool）
    ids = set()
    for p in glob.glob(os.path.join(REPO, "manifests", "tools", "*")):
        if p.endswith(".bak") or not p.endswith((".json", ".yaml")):
            continue
        s = open(p, encoding="utf-8").read()
        m = re.search(r'^\s*id:\s*"?([A-Za-z0-9_.\-]+)"?\s*$', s, re.M) or re.search(
            r'"id"\s*:\s*"([^"]+)"', s
        )
        if m:
            ids.add(m.group(1))
    con = ro_db()
    tool_ids = {r[0] for r in con.execute("SELECT tool_id FROM tool")}
    con.close()
    unreg = ids - tool_ids
    check(len(unreg) == 49, f"未注册期望 49，实测 {len(unreg)}")
    check("49" in doc, "文档未写 49")


# ---------- a5 基线指标采集方案 ----------
def c_a5():
    doc = read("05-baseline-metrics-plan.md")
    check(len(doc.splitlines()) >= 250, "a5 文档不足 250 行")
    for cid in ["C1", "C2", "C3", "C4", "C5", "C6"]:
        check(cid in doc, f"缺链路 {cid}")
    # 六条链路必须给采集口径
    check("duration_ms" in doc, "缺 duration_ms 口径")
    check("provisional" in doc.lower(), "阈值未标 provisional")
    # 基线真实性：tool_run 只有 7 行，knowledge 无耗时列
    con = ro_db()
    n = con.execute("SELECT COUNT(*) FROM tool_run").fetchone()[0]
    check(n == 7, f"tool_run 期望 7 行，实测 {n}")
    ms_cols = [r[1] for r in con.execute("PRAGMA table_info(knowledge)") if r[1].endswith("_ms")]
    check(not ms_cols, f"knowledge 表出现了耗时列 {ms_cols}，与方案结论冲突")
    zero = {t: con.execute(f"SELECT COUNT(*) FROM {t}").fetchone()[0] for t in ("agent_run", "artifact", "wsw_exchange")}
    con.close()
    check(all(v == 0 for v in zero.values()), f"零数据链路出现数据 {zero}")
    # 两次同参数基准必须留档
    bench = glob.glob(os.path.join(AUD, "baseline", "*.json"))
    check(len(bench) >= 2, f"baseline 基准报告期望 ≥2，实测 {len(bench)}")


# ---------- a6 非作者评审 ----------
def c_a6():
    doc = read("07-f1-product-review-ruling.md")
    check(len(doc.splitlines()) >= 100, "评审文件不足 100 行")
    for d in ["D-1", "D-2", "D-3", "D-4", "D-5", "D-6", "D-7", "D-8", "D-9"]:
        check(f"### {d}" in doc, f"缺缺陷条目 {d}")
    check("changes_requested" in doc, "缺评审结论")
    check("裁决一" in doc and "裁决二" in doc, "缺两个 PRD 口径裁决")
    # 评审人必须非作者
    check("产品经理" in doc and "非作者" in doc, "未声明评审人非作者")


# ---------- c-history 历史结论检索 ----------
def c_hist():
    doc = read("06-history-retrieval.md")
    check(len(doc.splitlines()) >= 60, "c-history 文档不足 60 行")
    check("沿用" in doc, "未写沿用项")
    check("推翻" in doc, "未写推翻项")
    check("25" in doc and "29" in doc, "未写 crate 数 25→29 的推翻")
    check("L0" in doc and "L1" in doc, "未识别 L0-L3 / L1-L4 命名冲突")


CHECKS = {
    "a1": c_a1,
    "a2": c_a2,
    "a3": c_a3,
    "a4": c_a4,
    "a5": c_a5,
    "a6": c_a6,
    "c-history": c_hist,
}

if __name__ == "__main__":
    cid = sys.argv[1] if len(sys.argv) > 1 else ""
    if cid not in CHECKS:
        print(f"未知 check-id: {cid}；可选 {list(CHECKS)}")
        sys.exit(2)
    CHECKS[cid]()
    if fails:
        print(f"FAIL {cid}:")
        for f in fails:
            print("  -", f)
        sys.exit(1)
    print(f"OK {cid}")
    sys.exit(0)
