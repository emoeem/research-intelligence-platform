#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
TMP_ROOT="$(mktemp -d /tmp/rip3-p6-e2e.XXXXXX)"
E2E_API_PORT="${RIP3_E2E_API_PORT:-17800}"
E2E_WEB_PORT="${RIP3_E2E_WEB_PORT:-15173}"
chmod 700 "$TMP_ROOT"
API_PID=""
VITE_PID=""
cleanup() {
  if [[ -n "$VITE_PID" ]]; then kill "$VITE_PID" 2>/dev/null || true; fi
  if [[ -n "$API_PID" ]]; then kill "$API_PID" 2>/dev/null || true; fi
  if [[ -n "$VITE_PID" ]]; then wait "$VITE_PID" 2>/dev/null || true; fi
  if [[ -n "$API_PID" ]]; then wait "$API_PID" 2>/dev/null || true; fi
  if [[ "${RIP3_KEEP_E2E_TMP:-0}" == "1" ]]; then
    echo "RIP3 E2E temp artifacts preserved: $TMP_ROOT"
  else
    rm -rf "$TMP_ROOT"
  fi
}
trap cleanup EXIT INT TERM

for tool in sqlite3 python node curl; do
  command -v "$tool" >/dev/null 2>&1 || { echo "missing required tool: $tool" >&2; exit 2; }
done
[[ -x "$REPO_ROOT/web/node_modules/.bin/playwright" ]] || {
  echo "Playwright is not installed in web/node_modules" >&2
  exit 2
}
[[ -x "$REPO_ROOT/target/debug/rp-tool" ]] || {
  echo "rp-tool binary is required to register the isolated read-only ToolRun fixture" >&2
  exit 2
}

MAIN_DB="$TMP_ROOT/main.db"
AUX_DB="$TMP_ROOT/aux.db"
RTIS_TEST_ROOT="$TMP_ROOT/rtis"
sqlite3 "$REPO_ROOT/migrations/platform.db" ".backup '$MAIN_DB'"
sqlite3 "$REPO_ROOT/migrations/platform.db" ".backup '$AUX_DB'"
chmod 600 "$MAIN_DB" "$AUX_DB"
mkdir -m 700 "$RTIS_TEST_ROOT"

# Seed only the disposable workflow DB with one explicitly read-only T0 tool.
# The worker queries the repository's local platform.db in read-only mode;
# ToolRun/workflow state is written only to AUX_DB.
"$REPO_ROOT/target/debug/rp-tool" register \
  --manifest "$REPO_ROOT/manifests/tools/rip.kb.keyword_search.json" \
  --db "$AUX_DB" >/dev/null

TOKEN="$(python - <<'PY'
import secrets
print(secrets.token_urlsafe(48))
PY
)"
LEGACY_TOKEN="$(python - <<'PY'
import secrets
print(secrets.token_urlsafe(48))
PY
)"

# Register a disposable caller/key pair in the copied main DB so the same
# bearer key is resolved by rp-server and the nested rp-mcp ToolRun process.
python - "$MAIN_DB" "$TOKEN" <<'PY'
import hashlib
import sqlite3
import sys
from datetime import datetime, timezone

db_path, token = sys.argv[1:]
now = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:23] + "Z"
caller_id = "caller-rip3-p6-e2e"
conn = sqlite3.connect(db_path)
try:
    conn.execute(
        "INSERT INTO caller(caller_id, display_name, permission_level, created_at) VALUES (?, ?, 'T0', ?)",
        (caller_id, "RIP3 P6 E2E", now),
    )
    conn.execute(
        "INSERT INTO api_key(key_hash, caller_id, label, created_at) VALUES (?, ?, ?, ?)",
        (hashlib.sha256(token.encode("utf-8")).hexdigest(), caller_id, "isolated-e2e", now),
    )
    conn.commit()
finally:
    conn.close()
PY

(
  cd "$REPO_ROOT"
  RP_HOST=127.0.0.1 \
  RP_PORT="$E2E_API_PORT" \
  RP_DB_PATH="$MAIN_DB" \
  RP_AUX_DB="$AUX_DB" \
  RP_RTIS_ROOT="$RTIS_TEST_ROOT" \
  RIP_PLUGIN_DB="$MAIN_DB" \
  RP_AUTH_TOKEN="$LEGACY_TOKEN" \
  RP_STATIC_DIR="$REPO_ROOT/apps/server/static" \
  RP_API_AUDIT_LOG="$TMP_ROOT/api-audit.jsonl" \
  python -u apps/server/rp_server.py
) >"$TMP_ROOT/api.log" 2>&1 &
API_PID=$!

ready=0
for _ in $(seq 1 40); do
  code="$(curl -sS -o /dev/null -w '%{http_code}' \
    -H "Authorization: Bearer $TOKEN" http://127.0.0.1:$E2E_API_PORT/api/overview 2>/dev/null || true)"
  if [[ "$code" == "200" ]]; then ready=1; break; fi
  sleep 0.25
done
if [[ "$ready" != "1" ]]; then
  cat "$TMP_ROOT/api.log" >&2
  echo "API did not become ready" >&2
  exit 1
fi

(
  cd "$REPO_ROOT/web"
  RP_API_TARGET=http://127.0.0.1:$E2E_API_PORT \
    npm run dev -- --host 127.0.0.1 --port "$E2E_WEB_PORT" --strictPort
) >"$TMP_ROOT/vite.log" 2>&1 &
VITE_PID=$!

ready=0
for _ in $(seq 1 60); do
  if curl -fsS http://127.0.0.1:$E2E_WEB_PORT/ >/dev/null 2>&1; then ready=1; break; fi
  sleep 0.25
done
if [[ "$ready" != "1" ]]; then
  cat "$TMP_ROOT/vite.log" >&2
  echo "Vite did not become ready" >&2
  exit 1
fi

cd "$REPO_ROOT/web"
RIP_TEST_TOKEN="$TOKEN" \
RIP_TEST_API_BASE=http://127.0.0.1:$E2E_API_PORT \
RIP_TEST_WEB_BASE=http://127.0.0.1:$E2E_WEB_PORT \
RIP_TEST_OUTPUT_DIR="$TMP_ROOT/playwright-results" \
RIP_TEST_SCREENSHOT="$TMP_ROOT/qrel-review.png" \
PW_CHROMIUM=/usr/bin/chromium \
  ./node_modules/.bin/playwright test -c playwright.rip3.config.ts

printf '\n=== API AUDIT SUMMARY ===\n'
python - "$TMP_ROOT/api-audit.jsonl" <<'PY'
import json, sys
from collections import Counter
from pathlib import Path
p=Path(sys.argv[1])
rows=[json.loads(line) for line in p.read_text().splitlines() if line.strip()] if p.exists() else []
counts=Counter(str(row.get("status")) for row in rows)
expected_503 = [
    row for row in rows
    if int(row.get("status") or 0) == 503
    and row.get("method") == "POST"
    and row.get("path") == "/api/qrel-review/batches"
]
unexpected_5xx = [
    row for row in rows
    if int(row.get("status") or 0) >= 500 and row not in expected_503
]
client_aborted_gets = [row for row in rows if int(row.get("status") or 0) == 499 and row.get("method") == "GET"]
unexpected_client_aborts = [row for row in rows if int(row.get("status") or 0) == 499 and row.get("method") != "GET"]
print(json.dumps({
    "requests": len(rows),
    "status_counts": dict(counts),
    "client_aborted_gets": len(client_aborted_gets),
    "unexpected_client_aborts": unexpected_client_aborts,
    "expected_qrel_503": len(expected_503),
    "non_2xx": [{"method": r.get("method"), "path": r.get("path"), "status": r.get("status")} for r in rows if int(r.get("status") or 0) >= 300 and int(r.get("status") or 0) != 499],
    "unexpected_5xx": unexpected_5xx,
}, indent=2))
if len(expected_503) != 1 or unexpected_5xx or unexpected_client_aborts:
    raise SystemExit(1)
PY
