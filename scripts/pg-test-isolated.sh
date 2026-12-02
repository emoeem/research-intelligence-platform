#!/usr/bin/env bash
# PG 集成测试隔离运行器。
#
# 为什么需要它：`RP_TEST_PG_DSN` 一旦指向一个有数据的库，集成测试就会
# 直接改写那个库（donor_governance 会 wipe 整个 workspace、phase7 会装
# 注入 trigger、stix_toolrun 会投影两万多条关系）。2026-12-01 一次真实
# 事故就是把 RP_TEST_PG_DSN 指到生产 rip_platform 上跑全量测试，污染了
# 14 张表，最后只能从备份整库重建。
#
# 本脚本做三件事：
#   1. 绝不接受"像生产"的库名（rip_platform / rip_m4_acceptance / 任何
#      在 RP_PG_PROTECTED_DATABASES 里列出的库）——直接退出。
#   2. 每个 test target 分配一个**独立**数据库，跑完即弃。测试之间不再
#      互相读残留、不再抢连接池、不再共享注入 trigger。
#   3. 失败时列出失败的 target 并保留该库（加 --keep-on-failure）便于复查。
#
# 用法：
#   scripts/pg-test-isolated.sh                 # 跑全部 PG 测试
#   scripts/pg-test-isolated.sh intel-db        # 只跑某包的测试
#   scripts/pg-test-isolated.sh --keep-on-failure
#
# 需要：能连到 PG（从 rip-data/dev/rip-platform-dsn.env 取管理 DSN，
# 或用 RP_PG_ADMIN_DSN 覆盖）。生产库本身只被 CREATE/DROP DATABASE 碰，
# 不读写任何业务表。

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

KEEP_ON_FAILURE=0
PACKAGE_FILTER=""
for arg in "$@"; do
  case "$arg" in
    --keep-on-failure) KEEP_ON_FAILURE=1 ;;
    -*) echo "unknown flag: $arg" >&2; exit 2 ;;
    *) PACKAGE_FILTER="$arg" ;;
  esac
done

# ── 管理 DSN ────────────────────────────────────────────────────────────
admin_dsn() {
  if [[ -n "${RP_PG_ADMIN_DSN:-}" ]]; then
    printf '%s' "$RP_PG_ADMIN_DSN"
    return
  fi
  local env_file="$REPO_ROOT/rip-data/dev/rip-platform-dsn.env"
  if [[ ! -f "$env_file" ]]; then
    echo "no admin DSN: set RP_PG_ADMIN_DSN or provide $env_file" >&2
    exit 1
  fi
  # 平台 DSN 文件是冻结格式（只允许 RP_PLATFORM_PG_DSN 一行），这里只读不 source。
  local platform
  platform="$(grep '^RP_PLATFORM_PG_DSN=' "$env_file" | head -1 | cut -d= -f2-)"
  if [[ -z "$platform" ]]; then
    echo "no RP_PLATFORM_PG_DSN in $env_file" >&2
    exit 1
  fi
  # 换库名到 postgres，仅用于 CREATE/DROP DATABASE。
  printf '%s' "${platform%/*}/postgres"
}

ADMIN="$(admin_dsn)"
BASE="${ADMIN%/*}"

psql_admin() { psql "$ADMIN" -v ON_ERROR_STOP=1 -tAqc "$1"; }

# ── 防呆：拒绝对生产库运行 ───────────────────────────────────────────────
# 名单里的库是长期存在的数据资产，测试绝不允许写入。
PROTECTED_DATABASES="${RP_PG_PROTECTED_DATABASES:-rip_platform,rip_m4_acceptance,rip_user_test_20261127,paradedb,postgres,template0,template1}"

is_protected() {
  local db="$1"
  local IFS=','
  for p in $PROTECTED_DATABASES; do
    [[ "$db" == "$p" ]] && return 0
  done
  return 1
}

# ── 收集 test target ────────────────────────────────────────────────────
# 只挑真正读 RP_TEST_PG_DSN 的 target：别的 target 不需要库，给它们开库
# 只会拖慢并制造幻觉（"这个测试要 PG"）。
mapfile -t TARGETS < <(
  cd "$REPO_ROOT"
  for f in crates/*/tests/*.rs; do
    grep -q 'RP_TEST_PG_DSN' "$f" 2>/dev/null || continue
    pkg="$(printf '%s' "$f" | cut -d/ -f2)"
    test_name="$(basename "$f" .rs)"
    if [[ -n "$PACKAGE_FILTER" && "$pkg" != "$PACKAGE_FILTER" ]]; then
      continue
    fi
    printf '%s\t%s\n' "$pkg" "$test_name"
  done | sort
)

if [[ ${#TARGETS[@]} -eq 0 ]]; then
  echo "no PG test targets matched (filter=${PACKAGE_FILTER:-<none>})" >&2
  exit 1
fi

STAMP="$(date +%Y%m%d%H%M%S)"
FAILED=()
CREATED=()

cleanup() {
  local db
  for db in "${CREATED[@]:-}"; do
    [[ -z "$db" ]] && continue
    if [[ $KEEP_ON_FAILURE -eq 1 && " ${FAILED[*]:-} " == *" $db "* ]]; then
      echo "kept failing database: $db" >&2
      continue
    fi
    psql_admin "DROP DATABASE IF EXISTS \"$db\"" >/dev/null 2>&1 || true
  done
}
trap cleanup EXIT

echo "admin: $ADMIN"
echo "targets: ${#TARGETS[@]}"
echo

for entry in "${TARGETS[@]}"; do
  pkg="${entry%%$'\t'*}"
  test_name="${entry##*$'\t'}"
  # 库名带包名与 target 名，便于失败时知道是谁留下的。
  db="rip_it_${STAMP}_$(printf '%s_%s' "$pkg" "$test_name" | tr 'A-Z' 'a-z' | tr -c 'a-z0-9_\n' '_' | cut -c1-40)"

  if is_protected "$db"; then
    echo "REFUSE: generated database name $db is protected" >&2
    exit 1
  fi

  psql_admin "DROP DATABASE IF EXISTS \"$db\"" >/dev/null 2>&1 || true
  psql_admin "CREATE DATABASE \"$db\"" >/dev/null
  CREATED+=("$db")

  test_dsn="$BASE/$db"

  # 迁移是 target 自己的事（各测试内部调 run_migrations），这里不预跑——
  # 有些测试要观测"从零迁移"的中间态。
  printf '%-14s %-34s ' "$pkg" "$test_name"
  if RP_TEST_PG_DSN="$test_dsn" RP_PG_DSN="$test_dsn" \
      cargo test --offline -p "$pkg" --test "$test_name" >"/tmp/pgtest_${STAMP}_${pkg}_${test_name}.log" 2>&1; then
    echo "ok"
  else
    echo "FAILED (log: /tmp/pgtest_${STAMP}_${pkg}_${test_name}.log)"
    FAILED+=("$db")
  fi
done

echo
if [[ ${#FAILED[@]} -eq 0 ]]; then
  echo "all isolated PG targets passed"
  exit 0
fi
echo "${#FAILED[@]} target(s) failed; databases kept: ${FAILED[*]}" >&2
exit 1
