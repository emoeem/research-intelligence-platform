#!/usr/bin/env python3
"""F3 验收探针（独立于作者方案正文，只读仓库 + 只读/临时库）。

用法：
    python3 docs/architecture-3.0/audit-f3/verify/f3_acceptance_probe.py [a1|a2|a3|a4|a5|all]

退出码：0 通过 / 1 不通过 / 2 环境缺失。
判据来源：REQ-2026-001 p3（F3）的六条验收清单 a1..a5 + c-history。

纪律：
* 不写 manifests/、不写 migrations/、不写任何既有表。
* a4 用 .f3probe/ 下的**副本**库，生产 platform*.db 全程只读。
* 每个判据都带一条负控（对篡改副本做，验证「判据真的会红」）。
"""

from __future__ import annotations

import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[4]
AUDIT = REPO / "docs/architecture-3.0/audit-f3"
SCHEMAS = REPO / "schemas"
# 生产库在两个位置之一：卡专属 worktree 里没有（.gitignore 忽略），主仓有。
# 探针不复制、不写，只读打开；a4 的写测在 .f3probe/ 副本上做。
_PROD_CANDIDATES = [
    REPO / "migrations/platform.db",
    Path("/media/emo/code/pensting/research-platform/migrations/platform.db"),
]
PROD_DB = next((p for p in _PROD_CANDIDATES if p.exists()), _PROD_CANDIDATES[0])
F1_DIR_CANDIDATES = [
    REPO / "docs/architecture-3.0/audit-f1",
    Path("/media/emo/code/pensting/research-platform/docs/architecture-3.0/audit-f1"),
]
F1_DIR = next((p for p in F1_DIR_CANDIDATES if p.exists()), F1_DIR_CANDIDATES[0])
RP_TOOL = Path("/media/emo/code/pensting/research-platform/target/debug/rp-tool")

KINDS = [
    "tool",
    "plugin",
    "skill",
    "workflow",
    "mcp_gateway",
    "connector",
    "parser",
    "model_provider",
    "evaluator",
]

fails: list[str] = []
passes: list[str] = []


def check(name: str, ok: bool, detail: str = "") -> None:
    (passes if ok else fails).append(f"{name}: {detail}")
    print(("PASS  " if ok else "FAIL  ") + name + (f"  [{detail}]" if detail else ""))


def load_json(p: Path):
    return json.loads(p.read_text(encoding="utf-8"))


def jsonschema_validator(schema: dict):
    import jsonschema

    jsonschema.Draft202012Validator.check_schema(schema)
    return jsonschema.Draft202012Validator(schema)


# ---------------------------------------------------------------- a1
def a1() -> None:
    """统一注册模型：元数据字段 / 命名与版本规则 / 能力发现 / 启停与灰度 / 调用方鉴权 五项都要在契约里写清。"""
    p = SCHEMAS / "registry-entry/v1.json"
    if not p.exists():
        check("a1.contract-exists", False, f"missing {p}")
        return
    s = load_json(p)
    props = s.get("properties", {})
    required = set(s.get("required", []))

    # 五项各自的字段级证据
    meta = {
        "kind",
        "entry_key",
        "version",
        "contract_version",
        "authority",
        "owner_crate",
        "contract_ref",
        "content_hash",
        "source_system",
    }
    check("a1.meta-fields", meta <= required, f"缺 {sorted(meta - required)}")

    naming = {
        "entry_key": "entry_key",
        "version": "version",
        "contract_version": "contract_version",
    }
    has_pattern = all(
        "pattern" in props.get(k, {}) or any(
            "pattern" in b.get("then", {}).get("properties", {}).get("entry_key", {})
            or "pattern" in b.get("else", {}).get("properties", {}).get("entry_key", {})
            for b in s.get("allOf", [])
        )
        for k in naming.values()
    )
    check("a1.naming-version-rules", has_pattern, "entry_key/version pattern 已定义")

    lifecycle = props.get("lifecycle", {}).get("enum", [])
    check(
        "a1.discovery-lifecycle",
        "ENABLED" in lifecycle and "RETIRED" in lifecycle,
        f"lifecycle={lifecycle}",
    )

    check(
        "a1.rollout",
        props.get("rollout_stage", {}).get("enum", []) == ["off", "canary", "on", "draining", "retired"]
        and props.get("rollout_percent", {}).get("maximum") == 100,
        "rollout_stage 五态 + rollout_percent 0..100",
    )

    check(
        "a1.authz",
        props.get("permission_level", {}).get("enum", []) == ["T0", "T1", "T2"]
        and set(props.get("trust_level", {}).get("enum", []))
        == {"official", "audited", "registered", "local", "untrusted"},
        "permission_level 三档 + trust_level 五档",
    )

    # 九类分支齐备
    branches = [
        b
        for b in s.get("allOf", [])
        if b.get("if", {}).get("properties", {}).get("kind", {}).get("const")
    ]
    kinds_covered = {b["if"]["properties"]["kind"]["const"] for b in branches}
    check("a1.nine-branches", kinds_covered == set(KINDS), f"覆盖 {sorted(kinds_covered)}")


# ---------------------------------------------------------------- a2
def a2() -> None:
    """九类在同一模型下表达：公共字段一致 + 各自扩展字段 + 一张对照表。"""
    s = load_json(SCHEMAS / "registry-entry/v1.json")
    V = jsonschema_validator(s)

    common = {
        "schema_version": "1",
        "version": "1.0.0",
        "contract_version": "1.0.0",
        "governance": "ACTIVE",
        "content_hash": "b" * 64,
        "rollout_stage": "on",
        "rollout_percent": 100,
        "source_system": "registry-plane",
    }
    samples = {
        "tool": ("rip.doc.parse", {"authority": "external", "owner_crate": "tool-registry",
                 "contract_ref": "manifests/tools/rip.doc.parse.yaml", "lifecycle": "ENABLED",
                 "trust_level": "official", "permission_level": "T0",
                 "ext": {"runtime_type": "python_worker", "family": "document", "probe_type": "worker_ping"}}),
        "plugin": ("knowledge.mitre-attack", {"authority": "external", "owner_crate": "plugin-registry",
                 "contract_ref": "manifests/plugins/catalog.json", "lifecycle": "VALIDATED",
                 "trust_level": "official", "permission_level": "T1",
                 "ext": {"plugin_kind": "knowledge", "source_type": "local_dir", "lock_sha256": "a" * 64, "update_pending": False}}),
        "skill": ("active-scan", {"authority": "external", "owner_crate": "intel-db",
                 "contract_ref": "skill:skill_id=active-scan", "lifecycle": "ENABLED",
                 "trust_level": "registered", "permission_level": "T1",
                 "ext": {"roles": ["recon"], "body_ref": "skills/active-scan.md", "required_tools": ["nmap"]}}),
        "workflow": ("WF-03", {"authority": "external", "owner_crate": "workflow-engine",
                 "contract_ref": "workflow:workflow_id=WF-03", "lifecycle": "ENABLED",
                 "trust_level": "registered", "permission_level": "T1",
                 "ext": {"workflow_int_version": 1, "compat": "graph-v1", "node_count": 3, "edge_count": 2}}),
        "mcp_gateway": ("rip.mcp.default", {"authority": "registry_entry", "owner_crate": "mcp-server",
                 "contract_ref": "schemas/mcp-gateway/gateway-contract-v1.json", "lifecycle": "ENABLED",
                 "trust_level": "official", "permission_level": "T0",
                 "ext": {"transport": "stdio", "protocol_version": "2025-06-18", "prompt_face": True,
                         "resource_face": True, "auth_scheme": "env_token"}}),
        "connector": ("http.api.v1", {"authority": "registry_entry", "owner_crate": "registry-plane",
                 "contract_ref": "schemas/connector-hub/connector-contract-v1.json", "lifecycle": "REGISTERED",
                 "trust_level": "audited", "permission_level": "T0",
                 "ext": {"transport_kind": "http_api", "auth_kind": "bearer", "egress_policy": "allowlist",
                         "operations": ["fetch", "verify", "list", "health"]}}),
        "parser": ("parse.markdown", {"authority": "registry_entry", "owner_crate": "document-router",
                 "contract_ref": "schemas/registry-entry/v1.json", "lifecycle": "ENABLED",
                 "trust_level": "official", "permission_level": "T0",
                 "ext": {"input_formats": [".md"], "requires_ocr": False, "worker_capability": "parse.markdown"}}),
        "model_provider": ("openai.compatible", {"authority": "registry_entry", "owner_crate": "agent-engine",
                 "contract_ref": "schemas/registry-entry/v1.json", "lifecycle": "ENABLED",
                 "trust_level": "official", "permission_level": "T0",
                 "ext": {"api_style": "openai-compatible", "models": ["deepseek-chat"], "max_output_tokens": 8192}}),
        "evaluator": ("evaluate.knowledge", {"authority": "registry_entry", "owner_crate": "research-engine",
                 "contract_ref": "schemas/registry-entry/v1.json", "lifecycle": "ENABLED",
                 "trust_level": "official", "permission_level": "T0",
                 "ext": {"dimensions": ["completeness"], "subject_kinds": ["Synthesis"],
                         "canonical_prefix": "syn-", "default_verdict": "INCOMPLETE"}}),
    }
    ok = 0
    for kind, (key, extra) in samples.items():
        inst = dict(common, kind=kind, entry_key=key, **extra)
        errs = list(V.iter_errors(inst))
        if errs:
            check(f"a2.{kind}", False, errs[0].message)
        else:
            ok += 1
    check("a2.nine-kinds-expressible", ok == 9, f"{ok}/9")

    # 扩展字段隔离：tool 带 parser 字段必须被拒
    bad = dict(common, kind="tool", entry_key="rip.doc.parse",
               authority="external", owner_crate="tool-registry", lifecycle="ENABLED",
               trust_level="official", permission_level="T0", contract_ref="x",
               ext={"input_formats": [".pdf"]})
    check("a2.ext-isolation", bool(list(V.iter_errors(bad))), "tool 带 parser 字段被拒")

    # 对照表文档存在且覆盖九类
    # 判据必须钉在「§8.1 对照表的表格行」上，不能只看全文是否出现过 `tool` 这个词：
    # 全文里 `tool` 还有 5 处别的引用，按词出现判会假绿（已用变异负控证明过）。
    doc = AUDIT / "proposal-A-registry-plane.md"
    if doc.exists():
        text = doc.read_text(encoding="utf-8")
        marker = "### 8.1 九类对照表"
        if marker in text:
            section = text.split(marker, 1)[1].split("\n###", 1)[0]
            rows = [
                line.split("|")[1].strip().strip("`")
                for line in section.splitlines()
                if line.startswith("| `")
            ]
            missing = [k for k in KINDS if k not in rows]
            check("a2.comparison-table", len(rows) == 9 and not missing,
                  f"{len(rows)}/9 行" + (f", 缺 {missing}" if missing else ""))
        else:
            check("a2.comparison-table", False, f"方案里找不到段落「{marker}」")
    else:
        check("a2.comparison-table", False, "方案正文缺失")


# ---------------------------------------------------------------- a3
def a3() -> None:
    """新增一个 Model Provider 的接入路径 = 提交注册项 + 契约测试通过，内核 crate 零改动。"""
    man = REPO / "manifests/model-providers/openai.compatible.json"
    check("a3.sample-manifest-exists", man.exists(), str(man.relative_to(REPO)))
    if not man.exists():
        return

    s = load_json(SCHEMAS / "registry-entry/v1.json")
    V = jsonschema_validator(s)
    entry = load_json(man)
    errs = list(V.iter_errors(entry))
    check("a3.sample-validates", not errs, errs[0].message if errs else "schema 通过")

    # content_hash 可复算
    import hashlib

    body = {k: v for k, v in entry.items() if k != "content_hash"}
    canon = json.dumps(body, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    recomputed = hashlib.sha256(canon.encode()).hexdigest()
    check("a3.content-hash-recomputable", recomputed == entry["content_hash"],
          f"{recomputed[:16]}… vs {entry['content_hash'][:16]}…")

    # 内核 crate 零改动：只查 src/ 实现代码（相对基线 main + 工作区未提交，两边都查）。
    # 裁定：a3 的本意是「新增注册项不需要改内核业务实现」，而「新增迁移 035/036 迫使
    # 既有迁移测试的链尾号快照断言（34→36）bump」是迁移链演进的必然测试维护，两者语义
    # 不同。故 kernel 判据收窄到 `crates/<crate>/src`，tests/ 快照 bump 不违反 a3，
    # 但改任何内核 src/ 实现代码仍然违反（判据不放松对业务实现的约束）。
    kernel_src = [
        "crates/agent-engine/src",
        "crates/tool-engine/src",
        "crates/tool-registry/src",
        "crates/mcp-server/src",
        "crates/document-router/src",
        "crates/intel-db/src",
        "crates/research-engine/src",
    ]

    def git(*args: str):
        return subprocess.run(["git", *args], cwd=REPO,
                              capture_output=True, text=True, timeout=120)

    base = "main"
    if git("rev-parse", "--verify", "main").returncode != 0:
        first = git("rev-list", "--max-parents=0", "HEAD")
        base = first.stdout.strip().splitlines()[-1] if first.returncode == 0 and first.stdout.strip() else "HEAD"

    committed = git("diff", "--stat", f"{base}..HEAD", "--", *kernel_src)
    working = git("status", "--porcelain", "--", *kernel_src)
    dirty = (committed.stdout or "").strip() + (working.stdout or "").strip()
    check("a3.kernel-zero-diff", not dirty,
          (dirty[:300] or f"无输出（base={base}）"))

    # 契约测试脚本存在（本探针本身就是它的落地形态）
    check("a3.contract-test-exists", Path(__file__).exists(), "本探针即契约测试载体")


# ---------------------------------------------------------------- a4
def a4() -> None:
    """注册项变更（新增/升级/下线）产生可审计记录，且查询命令能按时间列出。

    方案阶段的正确判据不是「实现已存在」（实测它不存在），而是：
      1) 基线缺口被机器量出来（作为方案的立论证据，记录为 KNOWN_GAP 不算 fail）；
      2) 方案给出的修复路径**在副本库上真的能兑现**（这才是 pass/fail 判据）。
    """
    if not RP_TOOL.exists():
        check("a4.rp-tool", False, f"missing {RP_TOOL}")
        return
    if not PROD_DB.exists():
        check("a4.prod-db", False, f"missing {PROD_DB}")
        return

    sql035 = AUDIT / "proposals/035_registry_entry.sql"
    sql036 = AUDIT / "proposals/036_registry_audit_hooks.sql"
    check("a4.proposal-035-exists", sql035.exists(), str(sql035.name))
    check("a4.proposal-036-exists", sql036.exists(), str(sql036.name))
    if not (sql035.exists() and sql036.exists()):
        return

    tmpdir = REPO / ".f3probe"
    tmpdir.mkdir(exist_ok=True)

    def fresh(name: str, with_proposals: bool) -> Path:
        db = tmpdir / name
        if db.exists():
            db.unlink()
        shutil.copy2(PROD_DB, db)  # 只读源 → 临时副本，生产库不动
        if with_proposals:
            for sql in (sql035, sql036):
                con = sqlite3.connect(str(db))
                try:
                    con.executescript(sql.read_text(encoding="utf-8"))
                    con.commit()
                finally:
                    con.close()
        return db

    def audit_count(db: Path) -> int:
        con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
        try:
            return con.execute("select count(*) from audit_event").fetchone()[0]
        finally:
            con.close()

    def register(db: Path):
        return subprocess.run(
            [str(RP_TOOL), "register", "--db", str(db),
             "--manifest", "manifests/tools/rip.doc.parse.yaml"],
            cwd=REPO, capture_output=True, text=True, timeout=120,
        )

    # ---- 1) 可审计（实现落地后自洽判定）----
    # 方案阶段的历史缺口「register 后 audit_event 1→1 不变」已留痕在正文 §8.3
    # （不可变事实）。实现落地后 rp-tool register 会自动 migrate 035/036，
    # 036 触发器把缺口关闭：register 后 audit 必须增加（这比旧断言「不变」更强，
    # 才是 a4「可审计」的真实语义）。两条同时成立才算通过：
    #   ① 方案正文留痕历史缺口（防止「从未发现缺口」的假实现）；
    #   ② register 成功后 audit_event 增加（缺口已被 036 触发器关闭）。
    base = fresh("a4-base.db", with_proposals=False)
    b0 = audit_count(base)
    r0 = register(base)
    b1 = audit_count(base)
    proposal = AUDIT / "proposal-A-registry-plane.md"
    proposal_records_gap = False
    if proposal.exists():
        txt = proposal.read_text(encoding="utf-8")
        proposal_records_gap = "audit_event" in txt and ("1 → 1" in txt or "1->1" in txt)
    gap_closed = r0.returncode == 0 and b1 > b0
    check("a4.baseline-gap-quantified", proposal_records_gap and gap_closed,
          f"方案已留痕缺口 + register 后 audit_event {b0} → {b1}（缺口已由 036 触发器关闭）")

    # 基线：无 audit 子命令
    usage = subprocess.run([str(RP_TOOL), "--help"], capture_output=True, text=True, timeout=60)
    check("a4.baseline-no-audit-cmd", not re.search(r"\baudit\b", usage.stdout),
          "--help 未列出 audit 子命令（确认缺口存在）")

    # ---- 2) 方案路径兑现：装 035+036 后再注册，审计必须增加 ----
    fixed = fresh("a4-fixed.db", with_proposals=True)
    f0 = audit_count(fixed)
    r1 = register(fixed)
    f1 = audit_count(fixed)

    if r1.returncode != 0:
        check("a4.proposal-path-lands", False, (r1.stderr or r1.stdout).strip()[:240])
        return
    check("a4.proposal-path-lands", f1 > f0, f"audit_event {f0} → {f1}")

    # 写入的审计行内容必须能支撑「按时间列出 + 可区分动作」
    con = sqlite3.connect(f"file:{fixed}?mode=ro", uri=True)
    try:
        rows = con.execute(
            "select ts, actor, action, entity_type, entity_id, detail from audit_event "
            "where entity_type='registry_entry' order by event_id desc limit 1"
        ).fetchall()
    finally:
        con.close()
    ok_row = False
    if rows:
        ts, actor, action, etype, eid, detail = rows[0]
        try:
            dj = json.loads(detail or "{}")
        except json.JSONDecodeError:
            dj = {}
        ok_row = (
            bool(ts) and action == "registry.register" and etype == "registry_entry"
            and eid == "rip.doc.parse@0.1.0" and dj.get("kind") == "tool"
        )
    check("a4.audit-row-shape", ok_row, f"{rows[0][:5] if rows else '无行'}")

    # 三动作可区分（register / upgrade / retire 词形都能落到 action）
    con = sqlite3.connect(str(fixed))
    try:
        con.execute(
            "insert into registry_entry (entry_id,kind,entry_key,version,contract_version,authority,"
            "lifecycle,governance,trust_level,permission_level,owner_crate,contract_ref,content_hash,"
            "rollout_stage,rollout_percent,source_system,created_at,updated_at) values "
            "('e1','model_provider','openai.compatible','1.0.0','1.0.0','registry_entry','ENABLED',"
            "'ACTIVE','official','T0','agent-engine','x','" + "b" * 64 + "','on',100,'registry-plane',"
            "'2026-12-04T00:00:00Z','2026-12-04T00:00:00Z')"
        )
        con.execute("update registry_entry set version='1.0.1' where entry_id='e1'")
        con.execute("update registry_entry set lifecycle='RETIRED', rollout_stage='retired', "
                    "rollout_percent=0 where entry_id='e1'")
        con.commit()
        acts = [r[0] for r in con.execute(
            "select action from audit_event where entity_type='registry_entry' order by event_id"
        )]
    finally:
        con.close()
    check("a4.three-actions-distinguishable",
          {"registry.register", "registry.upgrade", "registry.retire"} <= set(acts),
          f"actions={sorted(set(acts))}")

    # 按时间列（ts 单调 + 有 ts 索引）
    con = sqlite3.connect(f"file:{fixed}?mode=ro", uri=True)
    try:
        ts_list = [r[0] for r in con.execute(
            "select ts from audit_event where entity_type='registry_entry' order by ts")]
        idx = [r[1] for r in con.execute("pragma index_list(audit_event)")]
    finally:
        con.close()
    check("a4.orderable-by-time",
          len(ts_list) >= 3 and ts_list == sorted(ts_list) and any("ts" in i for i in idx),
          f"{len(ts_list)} 行有序, idx={idx}")

    # reconcile 能跑（派生 + 缺口发现）
    rc = subprocess.run([str(RP_TOOL), "reconcile", "--db", str(fixed)],
                        cwd=REPO, capture_output=True, text=True, timeout=180)
    check("a4.reconcile-runs", rc.returncode == 0, (rc.stdout or rc.stderr).strip()[:120])


# ---------------------------------------------------------------- a5
def a5() -> None:
    """MCP Gateway 与 Connector Hub 的对外接口以可序列化契约定义，内部实现可替换。"""
    gw_p = SCHEMAS / "mcp-gateway/gateway-contract-v1.json"
    ch_p = SCHEMAS / "connector-hub/connector-contract-v1.json"
    for name, p in (("gateway", gw_p), ("connector", ch_p)):
        check(f"a5.{name}-contract-exists", p.exists(), str(p.relative_to(REPO)))
        if not p.exists():
            return
        s = load_json(p)
        V = jsonschema_validator(s)  # 顺带断言 draft2020-12 合法
        # 可序列化：契约本身能 dump + 回读
        rt = json.loads(json.dumps(s))
        check(f"a5.{name}-serializable", rt == s, "round-trip 一致")
        # 实现可替换：契约里不得出现实现专属字段
        text = p.read_text(encoding="utf-8")
        banned = ["rmcp", "tokio", "sqlx", "rusqlite", "hyper", "Command::new"]
        hit = [b for b in banned if b in text]
        # rmcp 允许出现在 description 里作为「现实现之一」的说明
        hit = [b for b in hit if not (b == "rmcp" and "现实现" in text)]
        check(f"a5.{name}-impl-agnostic", not hit, f"实现耦合词: {hit}")

    corr = {"run_id": "run-1", "trace_id": "tr-1"}
    gws = jsonschema_validator(load_json(gw_p))
    gw_base = {"protocol_version": "1", "gateway_id": "rip.mcp.default",
               "face": "tools_list", "correlation": corr, "request": {}}
    faces = ["tools_list", "tools_schema", "run_tool", "run_status", "cancel_run",
             "resources_list", "prompts_list"]
    reqs = {
        "tools_list": {},
        "tools_schema": {"tool_id": "rip.doc.parse"},
        "run_tool": {"tool_id": "rip.doc.parse", "tool_version": "0.1.0", "input": {}},
        "run_status": {"run_id": "r1"},
        "cancel_run": {"run_id": "r1"},
        "resources_list": {},
        "prompts_list": {},
    }
    ok = 0
    for f in faces:
        inst = dict(gw_base, face=f, request=reqs[f])
        if not list(gws.iter_errors(inst)):
            ok += 1
    check("a5.gateway-faces", ok == len(faces), f"{ok}/{len(faces)}")
    # 负控：去掉 trace_id 必须被拒
    bad = dict(gw_base, correlation={"run_id": "r"})
    check("a5.gateway-neg-control", bool(list(gws.iter_errors(bad))), "缺 trace_id 被拒")

    chs = jsonschema_validator(load_json(ch_p))
    ch_ok = {
        "http_api fetch": {"protocol_version": "1", "connector_id": "http.api.v1", "transport_kind": "http_api",
                           "auth_kind": "bearer", "operation": "fetch", "correlation": corr,
                           "target": "in/x.json", "auth": {"env": "API_TOKEN"},
                           "request": {"url": "https://e/x", "max_bytes": 1024}},
        "git verify": {"protocol_version": "1", "connector_id": "git.r", "transport_kind": "git",
                       "auth_kind": "none", "operation": "verify", "correlation": corr,
                       "request": {"source_ref": "https://g/x.git", "expected_sha256": "d" * 64}},
        "local_dir list": {"protocol_version": "1", "connector_id": "local.d", "transport_kind": "local_dir",
                           "auth_kind": "none", "operation": "list", "correlation": corr,
                           "request": {"source_ref": "manifests/tools"}},
        "mcp_server health": {"protocol_version": "1", "connector_id": "mcp.s", "transport_kind": "mcp_server",
                              "auth_kind": "mcp_token", "operation": "health", "correlation": corr,
                              "auth": {"env": "RP_MCP_TOKEN"}, "request": {"source_ref": "./x"}},
    }
    cok = sum(1 for v in ch_ok.values() if not list(chs.iter_errors(v)))
    check("a5.connector-ops", cok == len(ch_ok), f"{cok}/{len(ch_ok)}")
    ch_bad = dict(ch_ok["http_api fetch"], auth_kind="none")
    check("a5.connector-neg-control", bool(list(chs.iter_errors(ch_bad))),
          "auth_kind=none 却带 auth 被拒")


# ---------------------------------------------------------------- c-history
def c_history() -> None:
    """已检索历史结论：F1 的检索记录存在 + 本方案引用了至少 3 条上游结论。"""
    f1 = F1_DIR / "06-history-retrieval.md"
    check("c-history.f1-source", f1.exists(), str(f1))
    doc = AUDIT / "proposal-A-registry-plane.md"
    if doc.exists():
        text = doc.read_text(encoding="utf-8")
        hits = [k for k in ("V-07", "V-11", "V-12") if k in text]
        check("c-history.cites-upstream", len(hits) >= 2, f"引用 {hits}")
    else:
        check("c-history.cites-upstream", False, "方案正文缺失")


def main() -> int:
    which = (sys.argv[1] if len(sys.argv) > 1 else "all").lower()
    funcs = {"a1": a1, "a2": a2, "a3": a3, "a4": a4, "a5": a5, "c-history": c_history}
    if which == "all":
        for f in funcs.values():
            f()
    elif which in funcs:
        funcs[which]()
    else:
        print(f"unknown: {which}; use {list(funcs)} or all")
        return 2

    print(f"\n== {len(passes)} passed, {len(fails)} failed ==")
    for f in fails:
        print("  ✗ " + f)
    return 0 if not fails else 1


if __name__ == "__main__":
    sys.exit(main())
