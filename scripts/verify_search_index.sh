#!/usr/bin/env bash
# scripts/verify_search_index.sh — 生产检索索引验收门（只读；默认拒收，退出码即判据）
#
# 背景：rip-data/derived/curated-poc-search.db 不是"建完就静止"的产物。
# 外部进程（rp_server 侧 / 别的会话 / 后台 rebuild）会按自己手上的源版本重建它。
# 2026-11-30 实测：把 attack-stix@0.1.1 版索引 mv 进去后 1 分钟内被重建成 @0.1.2。
# 所以"我刚建完"不能当验收证据，必须当场证明三件事：
#   1. 库是静默的（无 -journal 回放中，rollback journal 模式下 journal 在场 = 读不到）
#   2. 库里的源版本 = 数据库登记的 active 插件版本（证明没被别人的旧源盖掉）
#   3. 内容面与检索面同时达标（doc_count / CVE lane / 四条冒烟查询）
#
# 用法：
#   bash scripts/verify_search_index.sh
#   bash scripts/verify_search_index.sh --expect-attack-version 0.1.2
#   bash scripts/verify_search_index.sh --expect-doc-count 163597 --json
#
# 退出码：0 全过；1 有判据不达标；2 用法/环境错误。
# 红线：只读（SQLite ?mode=ro），不建库、不迁移、不触碰任何源库。


set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INDEX_DB="${REPO_ROOT}/rip-data/derived/curated-poc-search.db"
PLUGIN_DB="${REPO_ROOT}/migrations/dev-p6.db"
SEARCH_BIN="${REPO_ROOT}/target/debug/rp-search-index"
EXPECT_DOC_COUNT=""
EXPECT_ATTACK_VERSION=""
EXPECT_CVE_ACTIVE=""
AS_JSON=0
JOURNAL_WAIT_S="${RP_INDEX_JOURNAL_WAIT_S:-90}"   # 可由环境缩短，便于测试超时面

usage() { grep '^#   bash scripts' "${BASH_SOURCE[0]}" | sed 's/^#   //'; }
die() { echo "REJECT: $*" >&2; exit 2; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --expect-doc-count) EXPECT_DOC_COUNT="${2:?}"; shift 2 ;;
    --expect-attack-version) EXPECT_ATTACK_VERSION="${2:?}"; shift 2 ;;
    --expect-cve-active) EXPECT_CVE_ACTIVE="${2:?}"; shift 2 ;;
    --json) AS_JSON=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown arg: $1" ;;
  esac
done

[[ -f "$INDEX_DB" ]] || die "index db missing: $INDEX_DB"
[[ -f "$PLUGIN_DB" ]] || die "plugin db missing: $PLUGIN_DB"

# ---- 判据 1：静默性（journal 归零）------------------------------------------
# rollback journal 在场期间任何读都会报 "search index not ready"，
# 那不是损坏而是回放中；等它消失，超时才算失败。
waited=0
while [[ -e "${INDEX_DB}-journal" ]]; do
  if (( waited >= JOURNAL_WAIT_S )); then
    die "${INDEX_DB}-journal still present after ${JOURNAL_WAIT_S}s (rebuild in flight?)"
  fi
  sleep 3
  waited=$((waited + 3))
done

DB_MTIME="$(date -u -r "$INDEX_DB" '+%Y-%m-%dT%H:%M:%SZ')"
DB_SIZE="$(stat -c '%s' "$INDEX_DB")"

# ---- 判据 2+3：一次性读出索引事实 + 插件表 active 版本 ------------------------
read -r META_BUILT META_DOCS QUICK_CHECK CVE_ACTIVE ATTACK_IN_INDEX ATTACK_ACTIVE_PLUGIN < <(
python3 - "$INDEX_DB" "$PLUGIN_DB" <<'PY'
import sqlite3, sys

index_db, plugin_db = sys.argv[1], sys.argv[2]

def one(conn, sql, default="-"):
    row = conn.execute(sql).fetchone()
    return str(row[0]) if row and row[0] is not None else default

idx = sqlite3.connect(f"file:{index_db}?mode=ro", uri=True)
meta = dict(idx.execute(
    "SELECT key, value FROM search_index_meta WHERE key IN ('built_at','doc_count')"
).fetchall())
built = meta.get("built_at", "-")
docs = meta.get("doc_count", "-")
quick = one(idx, "PRAGMA quick_check", "unknown")
cve_active = one(idx,
    "SELECT count(*) FROM search_index_doc "
    "WHERE resource_id LIKE 'kse:knowledge.cve-v5%' AND governance='ACTIVE'", "0")
# 索引里真正占多数的 attack-stix 版本（历史残留版本可能并存）。
# resource_id 形如 kse:knowledge.attack-stix@0.1.2:catalog_entry:T1059 —— 在 Python 侧切，
# 不跟 SQLite 的 instr/substr 边界算术较劲。
_bucket = {}
for (rid,) in idx.execute(
    "SELECT resource_id FROM search_index_doc "
    "WHERE resource_id LIKE 'kse:knowledge.attack-stix@%'"
):
    try:
        ver = rid.split("attack-stix@", 1)[1].split(":", 1)[0]
    except IndexError:
        continue
    _bucket[ver] = _bucket.get(ver, 0) + 1
attack_index = max(_bucket, key=_bucket.get) if _bucket else "-"

plug = sqlite3.connect(f"file:{plugin_db}?mode=ro", uri=True)
attack_plugin = one(plug,
    "SELECT version FROM plugin "
    "WHERE plugin_id='knowledge.attack-stix' AND is_active=1 "
    "ORDER BY created_at DESC LIMIT 1")

print(built, docs, quick, cve_active, attack_index, attack_plugin)
PY
)

# ---- 输出 ---------------------------------------------------------------
FAIL=0
note() { if (( FAIL == 0 )); then FAIL=1; fi; ERRS+=("$1"); }
ERRS=()

[[ "$QUICK_CHECK" == "ok" ]] || note "quick_check=${QUICK_CHECK} (expect ok)"
[[ "$META_DOCS" =~ ^[0-9]+$ ]] || note "doc_count=${META_DOCS} (not an integer)"
[[ "$META_BUILT" != "-" ]] || note "search_index_meta.built_at missing (index not built?)"
[[ "$CVE_ACTIVE" =~ ^[0-9]+$ ]] || note "cve-v5 ACTIVE lane=${CVE_ACTIVE} (not an integer)"

if [[ -n "$EXPECT_DOC_COUNT" && "$META_DOCS" != "$EXPECT_DOC_COUNT" ]]; then
  note "doc_count=${META_DOCS} != expected ${EXPECT_DOC_COUNT}"
fi
if [[ -n "$EXPECT_CVE_ACTIVE" && "$CVE_ACTIVE" != "$EXPECT_CVE_ACTIVE" ]]; then
  note "cve-v5 ACTIVE=${CVE_ACTIVE} != expected ${EXPECT_CVE_ACTIVE}"
fi
if [[ -n "$EXPECT_ATTACK_VERSION" && "$ATTACK_IN_INDEX" != "$EXPECT_ATTACK_VERSION" ]]; then
  note "attack-stix in index=${ATTACK_IN_INDEX} != expected ${EXPECT_ATTACK_VERSION}"
fi

# 判据 2 的真身：索引里的源版本必须是库里登记为 active 的版本。
# 不等 = 索引用的是被外部重建前的旧源，验收无效。
if [[ "$ATTACK_IN_INDEX" != "-" && "$ATTACK_ACTIVE_PLUGIN" != "-" \
      && "$ATTACK_IN_INDEX" != "$ATTACK_ACTIVE_PLUGIN" ]]; then
  note "attack-stix drift: index=${ATTACK_IN_INDEX} but active plugin=${ATTACK_ACTIVE_PLUGIN} (index rebuilt from stale source)"
fi

# ---- 判据 3：检索面冒烟（CLI 直查，不经 rp_server）-------------------------
smoke_json() {
  local kw="$1"
  "$SEARCH_BIN" query --index-db "$INDEX_DB" --keywords "$kw" --limit 1 2>/dev/null
}
declare -a SMOKE_ROWS=()
if [[ -x "$SEARCH_BIN" ]]; then
  for kw in "T1059" "CVE-2026-99999" "SQL injection"; do
    out="$(smoke_json "$kw" || true)"
    total="$(python3 -c 'import json,sys
try: print(json.load(sys.stdin).get("total_matched", 0))
except Exception: print(-1)' <<<"${out}" )"
    [[ "$total" =~ ^[0-9]+$ ]] || total=-1
    (( total > 0 )) || note "smoke query '${kw}' returned ${total} hits"
    SMOKE_ROWS+=("${kw}|${total}")
  done
else
  note "search binary missing: ${SEARCH_BIN} (cargo build -p search-engine --bin rp-search-index)"
fi

print_report() {
  echo "index:      ${INDEX_DB}"
  echo "size:       ${DB_SIZE} B"
  echo "mtime(utc): ${DB_MTIME}"
  echo "built_at:   ${META_BUILT}"
  echo "doc_count:  ${META_DOCS}"
  echo "quick_check:${QUICK_CHECK}"
  echo "cve ACTIVE: ${CVE_ACTIVE}"
  echo "attack idx: ${ATTACK_IN_INDEX} (active plugin ${ATTACK_ACTIVE_PLUGIN})"
  local row
  for row in "${SMOKE_ROWS[@]}"; do echo "smoke:      ${row}"; done
  if (( FAIL != 0 )); then
    local e
    for e in "${ERRS[@]}"; do echo "FAIL:       ${e}"; done
    echo "RESULT:     FAIL (${#ERRS[@]} judgement(s) unmet)"
  else
    echo "RESULT:     PASS"
  fi
}

if (( AS_JSON == 1 )); then
  # 传参不靠"猜前缀"：先给 smoke 行数 N，前 N 个是 smoke（"query|total"），
  # 其后全部是 errors —— 否则一条不像 prefix 的失败信息会被静默吞掉。
  python3 - "$META_BUILT" "$META_DOCS" "$QUICK_CHECK" "$CVE_ACTIVE" \
            "$ATTACK_IN_INDEX" "$ATTACK_ACTIVE_PLUGIN" "$DB_MTIME" "$DB_SIZE" \
            "$FAIL" "${#SMOKE_ROWS[@]}" \
            "${SMOKE_ROWS[@]}" "${ERRS[@]}" <<'JSONEOF'
import json, sys

argv = sys.argv[1:]
(built, docs, quick, cve, atk_idx, atk_plug, mtime, size, fail, n_smoke) = argv[:10]
rest = argv[10:]
n_smoke = int(n_smoke)
smoke_part, err_part = rest[:n_smoke], rest[n_smoke:]

smoke = []
for row in smoke_part:
    k, _, t = row.partition("|")
    smoke.append({"query": k, "total_matched": None if t == "-1" else int(t)})

def as_int(v):
    return int(v) if v.isdigit() else v

print(json.dumps({
    "index": "rip-data/derived/curated-poc-search.db",
    "size_bytes": int(size),
    "mtime_utc": mtime,
    "built_at": built,
    "doc_count": as_int(docs),
    "quick_check": quick,
    "cve_v5_active": as_int(cve),
    "attack_stix_in_index": atk_idx,
    "attack_stix_active_plugin": atk_plug,
    "attack_stix_drift": atk_idx != atk_plug and "-" not in (atk_idx, atk_plug),
    "smoke": smoke,
    "failures": err_part,
    "result": "PASS" if fail == "0" else "FAIL",
}, ensure_ascii=False))
JSONEOF
else
  print_report
fi

exit "$FAIL"
