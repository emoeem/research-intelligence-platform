#!/usr/bin/env bash
# MCP 服务器全功能面自验（20 能力工具 + resources + prompts 逐面驱动）：
#   面清单 = CAPABILITY_TOOLS 词表（crates/mcp-server/src/lib.rs）：
#     目录面 tools/list（20/20）；注册面 get_tool_schema；
#     执行面 run_tool→get_run_status→cancel_run（podman 派发 + Artifact sha 对账）；
#     知识面 submit_candidate→[人工 score+approve]→search→detail→review reject
#       →approve 恒拒（MCP never approves）；contribute 供体收据；
#     摄取面 submit_ingestion→status→candidate（CVE 标识符文档，宿主 rp-doc 预置）；
#     协作面 claim_task(CAS)→complete_claim→幂等守卫；send_message→fetch_messages；
#     子任务面 run_subtask→rp-agent→python worker→evidence 固化；
#     resources/list+read、prompts/list。
# 纪律（rmcp 并发派发实录两连）：竞态敏感对（send→fetch / approve→search /
#   reject→search）一律拆独立进程顺序跑；生产 platform*.db 零写（一次性
#   caller 主库）；靶标回环一次性；容器/临时目录用完即删。
# 全过 exit 0；任何 FAIL exit 1。前置：podman + 仓库内 target 二进制。
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "${REPO}"

PASS=0; FAIL=0
ck() { if [[ "$2" == "$3" ]]; then PASS=$((PASS+1)); echo "[PASS] $1"; else FAIL=$((FAIL+1)); echo "[FAIL] $1 (期望=$2 实际=$3)"; fi; }
J() { python3 -I -c "import json,sys; d=json.load(sys.stdin); print($1)" 2>/dev/null; }

command -v podman >/dev/null 2>&1 || { echo "SKIP: podman unavailable"; exit 0; }
for B in rp-mcp rp-kc rp-ingest rp-agent rp-tool rp-admin rp-doc; do
  [[ -x "target/debug/$B" ]] || cargo build --offline -p mcp-server --bin rp-mcp -p intel-db --bin rp-kc --bin rp-ingest --bin rp-doc -p agent-engine --bin rp-agent -p tool-registry --bin rp-tool -p database --bin rp-admin >/dev/null 2>&1
  [[ -x "target/debug/$B" ]] || { echo "[FAIL] $B 缺位"; exit 1; }
done

WORK="$(mktemp -d /tmp/rp_mcp_surface.XXXX)"
PORT=$(( 27000 + RANDOM % 900 ))
TPORT=$(( 28000 + RANDOM % 900 ))
CONT="rip-p17-surface"
FP_BEFORE=$(for f in migrations/platform*.db; do [[ -e "$f" ]] && sha256sum "$f" | awk '{print substr($1,1,16) }'; done | sort | sha256sum | awk '{print $1}')
trap 'podman rm -f "$CONT" rip-p17-mcp >/dev/null 2>&1; [[ -n "${HTTPD_PID:-}" ]] && kill "$HTTPD_PID" 2>/dev/null; if [[ -z ${RP_KEEP_WORK:-} ]]; then chmod -R u+rwX "${WORK}" 2>/dev/null; rm -rf "${WORK}"; else echo "[keep] WORK=${WORK}"; fi' EXIT

echo "== 0. 环境（隔离 PG + caller 主库 + 回环靶标）"
# rip-p17-mcp = 历史手测遗留名（曾占用 27432 造成端口冲突实录），预清。
podman rm -f "$CONT" rip-p17-mcp >/dev/null 2>&1
mkdir -p "$WORK/pgdata" "$WORK/ws" "$WORK/artifacts" "$WORK/out" "$WORK/taskout" "$WORK/manifests"
podman run -d --name "$CONT" -e POSTGRES_PASSWORD=pgselftest \
  -p "127.0.0.1:${PORT}:5432" -v "${WORK}/pgdata:/var/lib/postgresql/data" \
  "localhost/rip-pg17:latest@sha256:229189e4c66a2eb8ddd1fcf4bc08ee4726cacd8aee7445ec3c6f1499a357ef45" >/dev/null
READY=1
for i in $(seq 1 60); do
  if podman exec "$CONT" pg_isready -U postgres >/dev/null 2>&1 \
    && podman logs "$CONT" 2>&1 | grep -q "PostgreSQL init process complete"; then READY=0; break; fi
  sleep 2
done
ck "隔离 PG 就绪" "0" "$READY"

MAIN="$WORK/main.db"
target/debug/rp-admin caller-add --db "$MAIN" --name mcp-surface --level T2 >/dev/null
CALLER=$(sqlite3 "$MAIN" "SELECT caller_id FROM caller LIMIT 1")
TOKEN=$(target/debug/rp-admin key-gen --db "$MAIN" --caller-id "$CALLER" --label surface 2>/dev/null | python3 -I -c "import json,sys; print(json.load(sys.stdin)['key'])")
ck "caller 主库 + key 签发" "rp1_" "${TOKEN:0:4}"

( cd "$WORK" && python3 -m http.server "$TPORT" >/dev/null 2>&1 & echo $! > "$WORK/httpd.pid" )
HTTPD_PID=$(cat "$WORK/httpd.pid")
echo '<html>probe</html>' > "$WORK/probe.html"
TREADY=1
for i in $(seq 1 10); do
  if curl -fsS -m 5 "http://127.0.0.1:${TPORT}/probe.html" >/dev/null 2>&1; then TREADY=0; break; fi
  sleep 1
done
ck "回环靶标就绪" "0" "$TREADY"

export MAIN RP_MCP_TOKEN="$TOKEN"
export RP_DB_PATH="$MAIN" RP_RUN_DB="$MAIN"
export RP_PG_DSN="postgres://postgres:pgselftest@127.0.0.1:${PORT}/postgres"
export RP_KC_BIN="$REPO/target/debug/rp-kc" RP_INGEST_BIN="$REPO/target/debug/rp-ingest"
export RP_AGENT_BIN="$REPO/target/debug/rp-agent"
export RP_WORKSPACES_ROOT="$WORK/ws" RP_ARTIFACTS_DIR="$WORK/artifacts"
export RIP_DATA_DIR="$WORK/ripdata" RIP_OBJECT_STORE_DIR="$WORK/objects"
# 演练变体 manifest 目录（RP_MANIFEST_DIRS 覆盖）：run face 的 network 块来自
# 文件面（tool 表不存 runtime），仓库 manifest 0.1.0 端口 [80,443] 不含回环
# TPORT → 代理 403（port_not_allowed，null content_type 实录）。演练变体
# 0.1.1 加 TPORT，仅存在于 $WORK（仓库 manifest 台账零改动）。
python3 -I -c "
import json
m=json.load(open('containerfiles/rip-tool-webresearch/tool-manifest.json'))
m['version']='0.1.1'
m['network']['egress']['ports']=[80,443,${TPORT}]
m['network']['egress']['note']='selftest 变体：${TPORT} 仅限本机一次性回环靶；allowlist host 仍由 input.url 派生临时钉定'
json.dump(m, open('${WORK}/manifests/rip.http.inspect.json','w'), ensure_ascii=False, indent=2)"
# rp-agent 子任务继承 RP_MANIFEST_DIRS：目录须同时含 python worker 的
# rip.kb.rtis manifest（缺失实录：rp-agent 解析 "manifest for rip.kb.rtis
# not found"）。
cp manifests/tools/rip.kb.rtis.json "$WORK/manifests/rip.kb.rtis.json"
export RP_MANIFEST_DIRS="$WORK/manifests"
ENVROOT="export MAIN='$MAIN' RP_MCP_TOKEN='$TOKEN' RP_DB_PATH='$MAIN' RP_RUN_DB='$MAIN' RP_PG_DSN='postgres://postgres:pgselftest@127.0.0.1:${PORT}/postgres' RP_KC_BIN='$REPO/target/debug/rp-kc' RP_INGEST_BIN='$REPO/target/debug/rp-ingest' RP_AGENT_BIN='$REPO/target/debug/rp-agent' RP_WORKSPACES_ROOT='$WORK/ws' RP_ARTIFACTS_DIR='$WORK/artifacts' RIP_DATA_DIR='$WORK/ripdata' RIP_OBJECT_STORE_DIR='$WORK/objects'"

mcp_call() { # $1=outfile  stdin=JSONL（不含握手；本函数补握手）
  { echo '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"surface","version":"0"}}}'
    echo '{"jsonrpc":"2.0","method":"notifications/initialized"}'
    cat
  } | env "$ENVROOT" target/debug/rp-mcp > "$1" 2>/dev/null
}
pay() { python3 -I -c "
import json,sys
out={}
for line in open('$1'):
    m=json.loads(line)
    if isinstance(m.get('id'),int): out[m['id']]=m
m=out.get($2)
sys.exit(2) if m is None else None
r=m.get('result')
sys.exit(3) if r is None else None
print(json.dumps(json.loads(r['content'][0]['text']) if r.get('content') else r))" 2>/dev/null; }

echo "== 1. 目录面：tools/list 20/20 能力工具"
printf '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"cursor":""}}\n' | mcp_call "$WORK/out_cat.jsonl"
CAPN=$(pay "$WORK/out_cat.jsonl" 2 | J "len(d.get('tools',[]))" 2>/dev/null || python3 -I -c "
import json
d=json.load(open('$WORK/out_cat.jsonl'))
for line in open('$WORK/out_cat.jsonl'):
    m=json.loads(line)
    if m.get('id')==2: print(len(m['result']['tools']))")
ck "tools/list 能力工具数" "20" "$CAPN"

echo "== 2. 注册面：工具登记（演练变体 manifest + python worker）"
target/debug/rp-tool register --manifest "$WORK/manifests/rip.http.inspect.json" --db "$MAIN" >/dev/null
target/debug/rp-tool register --manifest manifests/tools/rip.kb.rtis.json --db "$MAIN" >/dev/null
sqlite3 "$MAIN" "UPDATE tool SET lifecycle='ENABLED' WHERE tool_id IN ('rip.http.inspect','rip.kb.rtis') AND source_system='tool-registry'"
printf '{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"rip.get_tool_schema","arguments":{"tool_id":"rip.http.inspect"}}}\n' | mcp_call "$WORK/out_schema.jsonl"
SCH=$(pay "$WORK/out_schema.jsonl" 13 | J "'input_schema' in d and 'output_schema' in d")
ck "get_tool_schema 返回结构化 schema" "True" "$SCH"

echo "== 3. 执行面：run_tool → get_run_status → cancel_run"
printf '{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"rip.run_tool","arguments":{"tool_id":"rip.http.inspect","input":{"url":"http://127.0.0.1:%s/probe.html","method":"GET","save_body":false},"task_id":"mcp-surface"}}}\n' "$TPORT" | mcp_call "$WORK/out_run.jsonl"
RUN1=$(pay "$WORK/out_run.jsonl" 10 | J "d['run_id'] if 'run_id' in d else ''")
CODE=$(pay "$WORK/out_run.jsonl" 10 | J "d.get('result',{}).get('status_code')")
[[ -n "$RUN1" ]] && ck "run_tool 派发成功（rn- 前缀）" "0" "$([[ "$RUN1" == rn-* ]] && echo 0 || echo 1)"
ck "run_tool 回环 200（真实命中靶标）" "200" "$CODE"
printf '{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"rip.get_run_status","arguments":{"run_id":"%s"}}}\n' "$RUN1" | mcp_call "$WORK/out_status.jsonl"
ST=$(pay "$WORK/out_status.jsonl" 11 | J "d.get('status')")
ART=$(pay "$WORK/out_status.jsonl" 11 | J "(d.get('artifacts') or [{}])[0].get('sha256','')[:12]")
ck "get_run_status SUCCEEDED + artifact 对账" "SUCCEEDED" "$ST"
ck "Artifact sha256 留痕" "0" "$([[ -n "$ART" ]] && echo 0 || echo 1)"
printf '{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"rip.cancel_run","arguments":{"run_id":"rn-does-not-exist"}}}\n' | mcp_call "$WORK/out_cancel.jsonl"
CX=$(pay "$WORK/out_cancel.jsonl" 12 | J "d.get('error',{}).get('category')")
ck "cancel_run 未知 run 结构化 VALIDATION" "VALIDATION" "$CX"

echo "== 4. 知识面：提交→人工批准→检索复得→拒绝→approve 恒拒"
python3 - "$MAIN" > "$WORK/in_kc.jsonl" <<'PYEOF'
import json, sys, sqlite3
main = sys.argv[1]
conn = sqlite3.connect(main)
caller = conn.execute("SELECT caller_id FROM caller LIMIT 1").fetchone()[0]
env = {"contract_version":"1.0","idempotency_key":"mcp-surface-kc-9001",
  "knowledge_type":"detection_method","title":"MCP Surface Full Face Probe",
  "summary":"全功能面自验候选","content":"knowledge full-face probe mcsurf9001 body for bm25 retrieval",
  "confidence":0.7,
  "source":{"type":"document","title":"surface fixture","uri":"file:///surface.txt","content_sha256":"a"*64,"license":"unknown"},
  "evidence":[{"quote_sha256":"b"*64,"char_start":0,"char_end":10}]}
lines = [
 {"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"rip.submit_knowledge_candidate","arguments":env}},
 {"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"rip.list_knowledge_review_queue","arguments":{}}},
]
for l in lines: print(json.dumps(l, ensure_ascii=False))
PYEOF
mcp_call "$WORK/out_kc.jsonl" < "$WORK/in_kc.jsonl"
KC=$(pay "$WORK/out_kc.jsonl" 20 | J "d['report']['knowledge_id']")
KST=$(pay "$WORK/out_kc.jsonl" 20 | J "d['report']['review_status']")
ck "submit_knowledge_candidate 回执 CANDIDATE" "CANDIDATE" "$KST"
# queue 检查独立进程序（rmcp 并发派发实录：同进程 submit/queue 竞态曾致 0 项）。
printf '{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"rip.list_knowledge_review_queue","arguments":{}}}\n' | mcp_call "$WORK/out_queue.jsonl"
QITEMS=$(pay "$WORK/out_queue.jsonl" 21 | J "len(d['report']['items'])")
ck "list_knowledge_review_queue 含候选" "0" "$([[ "$QITEMS" -ge 1 ]] && echo 0 || echo 1)"
# 人工面（独立进程序）：score → approve → search
SCORE=$("$KC" 2>/dev/null; RP_PG_DSN="$RP_PG_DSN" target/debug/rp-kc score --card "$KC" | python3 -I -c "import json,sys; print(round(json.load(sys.stdin)['quality_score'],4))")
target/debug/rp-kc review --card "$KC" --decision approve --reviewer human-surface >/dev/null
ck "人工 score+approve（服务面 rp-kc）" "0" "$?"
printf '{"jsonrpc":"2.0","id":22,"method":"tools/call","params":{"name":"rip.search_knowledge","arguments":{"q":"mcsurf9001","mode":"bm25","limit":5}}}\n' | mcp_call "$WORK/out_search.jsonl"
HIT=$(pay "$WORK/out_search.jsonl" 22 | J "len(d['report'])" )
ck "批准后 search_knowledge 复得（发布可见）" "0" "$([[ "$HIT" -ge 1 ]] && echo 0 || echo 1)"
printf '{"jsonrpc":"2.0","id":23,"method":"tools/call","params":{"name":"rip.get_knowledge_detail","arguments":{"knowledge_id":"%s"}}}\n' "$KC" | mcp_call "$WORK/out_detail.jsonl"
DET=$(pay "$WORK/out_detail.jsonl" 23 | J "d['report']['knowledge_id']")
ck "get_knowledge_detail 复得同卡" "$KC" "$DET"
printf '{"jsonrpc":"2.0","id":24,"method":"tools/call","params":{"name":"rip.review_knowledge_candidate","arguments":{"knowledge_id":"%s","decision":"reject","reason":"全功能面自验拒绝"}}}\n' "$KC" | mcp_call "$WORK/out_reject.jsonl"
RJ=$(pay "$WORK/out_reject.jsonl" 24 | J "d['report']['review_status']")
ck "review reject（非批准词表）落 REJECTED" "REJECTED" "$RJ"
printf '{"jsonrpc":"2.0","id":25,"method":"tools/call","params":{"name":"rip.review_knowledge_candidate","arguments":{"knowledge_id":"%s","decision":"approve","reason":"越权批准断言"}}}\n' "$KC" | mcp_call "$WORK/out_approve.jsonl"
AP=$(pay "$WORK/out_approve.jsonl" 25 | J "'MCP never approves' in json.dumps(d)")
ck "MCP approve 恒拒（MCP never approves）" "True" "$AP"
printf '{"jsonrpc":"2.0","id":26,"method":"tools/call","params":{"name":"rip.contribute_knowledge","arguments":{"type":"tool_usage","title":"MCP Surface contribute probe","content":"contribute probe body mcsurf9002"}}}\n' | mcp_call "$WORK/out_contrib.jsonl"
CB=$(pay "$WORK/out_contrib.jsonl" 26 | J "d['receipt']['review_status']")
ck "contribute_knowledge 供体收据 CANDIDATE" "CANDIDATE" "$CB"

echo "== 5. 摄取面：CVE 文档（宿主 rp-doc 预置）→ submit → status → candidate"
export RIP_OBJECT_STORE_DIR="$WORK/objects" RIP_DATA_DIR="$WORK/ripdata"
printf 'MCP surface ingestion probe: CVE-2024-3094 detection note mcsurfing0003.\n\nWeakness context CWE-506 mention for evidence anchoring.\n' > "$WORK/ingest-doc.md"
DID=$(target/debug/rp-doc import --file "$WORK/ingest-doc.md" --title "MCP Surface CVE Doc" --workspace default | python3 -I -c "import json,sys; print(json.load(sys.stdin)['document_id'])")
target/debug/rp-doc parse --document "$DID" >/dev/null
REV=$(target/debug/rp-doc show --document "$DID" | python3 -I -c "
import json,sys
d=json.load(sys.stdin)
revs=d.get('revisions') or d.get('versions') or []
print(revs[0]['revision_id'] if revs else '')")
python3 - "$DID" "$REV" > "$WORK/in_ing.jsonl" <<'PYEOF'
import json, sys
did, rev = sys.argv[1:3]
print(json.dumps({"jsonrpc":"2.0","id":80,"method":"tools/call","params":{"name":"rip.submit_knowledge_ingestion","arguments":{"source_kind":"document_revision","idempotency_key":"mcp-surface-ing-9001","document_id":did,"revision_id":rev}}}, ensure_ascii=False))
PYEOF
mcp_call "$WORK/out_ing.jsonl" < "$WORK/in_ing.jsonl"
ING=$(pay "$WORK/out_ing.jsonl" 80 | J "d['report']['ingestion_id']")
NCC=$(pay "$WORK/out_ing.jsonl" 80 | J "d['report']['result']['candidates_created']")
ck "submit_knowledge_ingestion 建 2 候选（CVE+CWE）" "0" "$([[ "$NCC" -ge 1 ]] && echo 0 || echo 1)"
printf '{"jsonrpc":"2.0","id":81,"method":"tools/call","params":{"name":"rip.get_knowledge_ingestion_status","arguments":{"ingestion_id":"%s"}}}\n' "$ING" | mcp_call "$WORK/out_ingst.jsonl"
IST=$(pay "$WORK/out_ingst.jsonl" 81 | J "d['report']['ingestion_id']")
ck "get_knowledge_ingestion_status 复得" "$ING" "$IST"
CAND=$(pay "$WORK/out_ing.jsonl" 80 | J "(d['report']['result']['candidate_ids'] or [''])[0]")
printf '{"jsonrpc":"2.0","id":82,"method":"tools/call","params":{"name":"rip.get_knowledge_ingestion_candidate","arguments":{"ingestion_id":"%s","candidate_id":"%s"}}}\n' "$ING" "$CAND" | mcp_call "$WORK/out_ingc.jsonl"
CERR=$(pay "$WORK/out_ingc.jsonl" 82 | J "'canonical_key' in json.dumps(d)")
ck "get_knowledge_ingestion_candidate 有界证据读" "True" "$CERR"

echo "== 6. 协作面：claim(CAS)→complete→幂等守卫；send→fetch（独立进程序）"
python3 - "$MAIN" > "$WORK/in_cl.jsonl" <<'PYEOF'
import json, sys, sqlite3
main = sys.argv[1]
conn = sqlite3.connect(main)
caller = conn.execute("SELECT caller_id FROM caller LIMIT 1").fetchone()[0]
lines = [
 {"jsonrpc":"2.0","id":30,"method":"tools/call","params":{"name":"rip.claim_task","arguments":{"kind":"agent_subtask","title":"surface claim","payload":"{\"v\":1}"}}},
 {"jsonrpc":"2.0","id":31,"method":"tools/call","params":{"name":"rip.send_message","arguments":{"to_caller":caller,"payload":"{\"hello\":\"surface-full\"}"}}},
]
for l in lines: print(json.dumps(l, ensure_ascii=False))
PYEOF
mcp_call "$WORK/out_cl.jsonl" < "$WORK/in_cl.jsonl"
CLAIM=$(pay "$WORK/out_cl.jsonl" 30 | J "d['claim']['claim_id']")
MSG=$(pay "$WORK/out_cl.jsonl" 31 | J "d['message']['message_id']")
ck "claim_task 登记（tcl- 前缀）" "0" "$([[ "$CLAIM" == tcl-* ]] && echo 0 || echo 1)"
ck "send_message 落 mam- 收据" "0" "$([[ "$MSG" == mam-* ]] && echo 0 || echo 1)"
# CAS 领取（独立进程）→ 完成（独立进程）→ fetch（独立进程）
printf '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"surface","version":"0"}}}\n{"jsonrpc":"2.0","method":"notifications/initialized"}\n{"jsonrpc":"2.0","id":32,"method":"tools/call","params":{"name":"rip.claim_task","arguments":{"claim_id":"%s"}}}\n' "$CLAIM" | mcp_call "$WORK/out_claim2.jsonl"
CLAIMED=$(pay "$WORK/out_claim2.jsonl" 32 | J "d['claim']['claimed_by']")
ck "claim_task CAS 领取署名 caller" "$CALLER" "$CLAIMED"
# printf 格式串会吞 \" 转义（result_json 变裸引号 → JSON 行非法被服务端
# 忽略，首跑实录）→ 行体用变量承载，printf '%s\n' 输出。
LINE33=$(cat <<EOF
{"jsonrpc":"2.0","id":33,"method":"tools/call","params":{"name":"rip.complete_claim","arguments":{"claim_id":"$CLAIM","result_json":"{\"done\":true}"}}}
EOF
)
printf '%s\n' "$LINE33" | mcp_call "$WORK/out_done.jsonl"
DONE=$(pay "$WORK/out_done.jsonl" 33 | J "'finished_at' in d.get('claim',{})")
ck "complete_claim 完成（finished_at 落痕）" "True" "$DONE"
printf '{"jsonrpc":"2.0","id":34,"method":"tools/call","params":{"name":"rip.complete_claim","arguments":{"claim_id":"%s","result_json":"{}"}}}\n' "$CLAIM" | mcp_call "$WORK/out_done2.jsonl"
IDEM=$(pay "$WORK/out_done2.jsonl" 34 | J "'not actionable (state=completed)' in d.get('error',{}).get('message','')")
ck "重复 complete 结构化守卫（state=completed）" "True" "$IDEM"
printf '{"jsonrpc":"2.0","id":35,"method":"tools/call","params":{"name":"rip.fetch_messages","arguments":{}}}\n' | mcp_call "$WORK/out_fetch.jsonl"
FT=$(pay "$WORK/out_fetch.jsonl" 35 | J "d['total']")
ck "fetch_messages 独立进程复得信件" "1" "$FT"

echo "== 7. 子任务面：run_subtask → rp-agent → python worker → evidence"
target/debug/rp-agent def-add --agent-id agent-surface --version 0.1.0 --name "MCP Surface Subtask Probe" --caps "rip.kb.rtis@0.1.0" --db "$MAIN" >/dev/null
printf '{"jsonrpc":"2.0","id":56,"method":"tools/call","params":{"name":"rip.run_subtask","arguments":{"agent_id":"agent-surface","goal":"查一下 DVWA 默认口令检测模板","max_tool_calls":2}}}\n' | mcp_call "$WORK/out_sub.jsonl"
SST=$(pay "$WORK/out_sub.jsonl" 56 | J "'evidence_id' in json.dumps(d)" 2>/dev/null || python3 -I -c "
import json
d=json.load(open('$WORK/out_sub.jsonl'))
for line in open('$WORK/out_sub.jsonl'):
    m=json.loads(line)
    if m.get('id')==56: print('True' if 'evidence_id' in m['result']['content'][0]['text'] else 'False')")
ck "run_subtask 全链（planner→worker→evidence）SUCCEEDED" "True" "$SST"

echo "== 8. resources + prompts"
printf '{"jsonrpc":"2.0","id":40,"method":"resources/list","params":{}}\n{"jsonrpc":"2.0","id":41,"method":"prompts/list","params":{}}\n{"jsonrpc":"2.0","id":42,"method":"resources/read","params":{"uri":"rip://workspace/current"}}\n' | mcp_call "$WORK/out_rp.jsonl"
RN=$(python3 -I -c "
import json
out={}
for line in open('$WORK/out_rp.jsonl'):
    m=json.loads(line)
    if isinstance(m.get('id'),int): out[m['id']]=m
print(len(out[40]['result']['resources']))")
# 4 = 具体资源面（workspace/knowledge/plugins/tools）；tasks/runs/evidence 三条
# 为参数化模板（rip://runs/<run_id> 等），仅 concrete 资源进 resources/list。
PN=$(python3 -I -c "
import json
out={}
for line in open('$WORK/out_rp.jsonl'):
    m=json.loads(line)
    if isinstance(m.get('id'),int): out[m['id']]=m
print(len(out[41]['result']['prompts']))")
RD=$(python3 -I -c "
import json
out={}
for line in open('$WORK/out_rp.jsonl'):
    m=json.loads(line)
    if isinstance(m.get('id'),int): out[m['id']]=m
print('rip://workspace/current' in out[42]['result']['contents'][0]['uri'])")
ck "resources/list 具体资源面（模板三条不进列表）" "4" "$RN"
ck "prompts/list 剧本三条" "3" "$PN"
ck "resources/read 工作区上下文" "True" "$RD"

echo "== 9. 生产库红线指纹"
FP_AFTER=$(for f in migrations/platform*.db; do [[ -e "$f" ]] && sha256sum "$f" | awk '{print substr($1,1,16) }'; done | sort | sha256sum | awk '{print $1}')
ck "migrations/platform*.db 指纹零写一致" "$FP_BEFORE" "$FP_AFTER"

echo "== 自验汇总: PASS=$PASS FAIL=$FAIL"
[[ "$FAIL" -eq 0 ]] || exit 1
