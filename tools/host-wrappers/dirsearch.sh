#!/bin/bash
# dirsearch 宿主 shim：原 /usr/bin/dirsearch 是 /bin/sh 包装脚本，内部按名调用
# python/perl；rip native 派发把 PATH 钉成 binary 父目录，故此处恢复
# 标准 PATH 后再 exec 原始入口。不引入任何凭据类环境变量。
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin
export HOME="${HOME:-/tmp}"
export TMPDIR="${TMPDIR:-/tmp}"
export LANG=C.UTF-8
exec /usr/bin/dirsearch "$@"
