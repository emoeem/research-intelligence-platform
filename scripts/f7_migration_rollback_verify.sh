#!/usr/bin/env bash
# F7 a3 可执行验证：035/036 迁移 + 触发器功能 + 回滚（在副本库上跑，不动生产库）
set -euo pipefail

# 定位 sqlite3（runner PATH 可能不含 /usr/sbin）
SQLITE3="$(command -v sqlite3 || true)"
if [ -z "$SQLITE3" ]; then
  SQLITE3=/usr/sbin/sqlite3
fi
[ -x "$SQLITE3" ] || { echo "FAIL: sqlite3 不可用"; exit 2; }

# 主库与迁移目录（可用参数覆盖）
SRC_DB="${1:-/media/emo/code/pensting/research-platform/migrations/platform.db}"
MIG_DIR="${2:-/media/emo/code/pensting/research-platform/.agents/worktrees/REQ-2026-001-03-076c1b5d/migrations}"

[ -f "$SRC_DB" ] || { echo "FAIL: 主库不存在 $SRC_DB"; exit 2; }
[ -f "$MIG_DIR/035_registry_entry.sql" ] || { echo "FAIL: 迁移 035 不存在"; exit 2; }
[ -f "$MIG_DIR/036_registry_audit_hooks.sql" ] || { echo "FAIL: 迁移 036 不存在"; exit 2; }

TMP="$(mktemp -d)/platform-verify.db"
trap 'rm -f "$TMP" 2>/dev/null || true' EXIT

cp "$SRC_DB" "$TMP"

# 1) 迁移前基线
BEFORE_AUDIT="$("$SQLITE3" "$TMP" "SELECT COUNT(*) FROM audit_event;")"

# 2) 应用迁移
"$SQLITE3" "$TMP" < "$MIG_DIR/035_registry_entry.sql" || { echo "FAIL: 035 应用失败"; exit 1; }
"$SQLITE3" "$TMP" < "$MIG_DIR/036_registry_audit_hooks.sql" || { echo "FAIL: 036 应用失败"; exit 1; }

# 3) 新表 + 触发器存在性
for obj in registry_entry registry_entry_ext registry_entry_rollout registry_contract_test trg_registry_entry_insert trg_registry_entry_update trg_tool_version_insert; do
  n="$("$SQLITE3" "$TMP" "SELECT COUNT(*) FROM sqlite_master WHERE name='$obj';")"
  [ "$n" = "1" ] || { echo "FAIL: $obj 未建立"; exit 1; }
done

# 4) 触发器功能：INSERT registry_entry 应触发 audit_event +1
HASH="$(printf 'a%.0s' $(seq 1 64))"
"$SQLITE3" "$TMP" "INSERT INTO registry_entry (entry_id,kind,entry_key,version,contract_version,authority,lifecycle,governance,trust_level,permission_level,owner_crate,contract_ref,content_hash,rollout_stage,rollout_percent,source_system,created_at,updated_at,schema_version) VALUES ('test-entry-1','tool','test.tool','1.0.0','1.0.0','external','REGISTERED','ACTIVE','registered','T1','tool-registry','tool:t1','$HASH','off',0,'test','2026-12-04T00:00:00Z','2026-12-04T00:00:00Z',1);" \
  || { echo "FAIL: INSERT registry_entry 失败"; exit 1; }
AFTER_AUDIT="$("$SQLITE3" "$TMP" "SELECT COUNT(*) FROM audit_event;")"
[ "$AFTER_AUDIT" = "$((BEFORE_AUDIT + 1))" ] || { echo "FAIL: 触发器未留审计（$BEFORE_AUDIT -> $AFTER_AUDIT）"; exit 1; }

# 5) 回滚：DROP 新表 + 触发器
"$SQLITE3" "$TMP" "DROP TRIGGER IF EXISTS trg_registry_entry_insert; DROP TRIGGER IF EXISTS trg_registry_entry_update; DROP TRIGGER IF EXISTS trg_tool_version_insert; DROP TABLE IF EXISTS registry_contract_test; DROP TABLE IF EXISTS registry_entry_rollout; DROP TABLE IF EXISTS registry_entry_ext; DROP TABLE IF EXISTS registry_entry;" \
  || { echo "FAIL: 回滚失败"; exit 1; }

# 6) 回滚后新对象归零 + 既有表保留
LEFT="$("$SQLITE3" "$TMP" "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'registry%' OR name LIKE 'trg_registry%' OR name LIKE 'trg_tool_version%';")"
[ "$LEFT" = "0" ] || { echo "FAIL: 回滚后残留 $LEFT 个新对象"; exit 1; }
TOOLVER="$("$SQLITE3" "$TMP" "SELECT COUNT(*) FROM sqlite_master WHERE name='tool_version';")"
[ "$TOOLVER" = "1" ] || { echo "FAIL: 既有表 tool_version 受损"; exit 1; }
AUDITTBL="$("$SQLITE3" "$TMP" "SELECT COUNT(*) FROM sqlite_master WHERE name='audit_event';")"
[ "$AUDITTBL" = "1" ] || { echo "FAIL: 既有表 audit_event 受损"; exit 1; }

echo "PASS: 迁移+触发器+回滚全部通过（审计 $BEFORE_AUDIT -> $AFTER_AUDIT，回滚后新对象归零、既有表保留）"
exit 0
