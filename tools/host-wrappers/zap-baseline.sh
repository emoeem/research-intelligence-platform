#!/bin/bash
# zap 基线扫描宿主包装：rip native_rust 派发把 PATH 钉成 binary 父目录，
# 而 zap.sh 需要标准 PATH 与 JAVA。此处只补 PATH/HOME/TMPDIR 三者，
# 不引入凭据类变量（SSH_AUTH_SOCK/HTTP_PROXY 等仍结构性不存在）。
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin
export HOME="${HOME:-/tmp}"
export TMPDIR="${TMPDIR:-/tmp}"
exec /usr/share/zaproxy/zap.sh "$@"
