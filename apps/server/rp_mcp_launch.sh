#!/usr/bin/env bash
# rp-mcp stdio 启动器（ZCode / DSH MCP 注册单点；env 全部在此，客户端配置零 env）。
# 用法：客户端以本脚本为 command（stdio MCP）。
# 令牌：.rp-mcp-token（gitignored，600）= rp-admin key-gen 签发的 rp1_ 钥明文；
# 轮换 = 重发钥 → 覆写该文件 → 客户端重连。凭据纪律：钥不进仓库。
set -euo pipefail
REPO="/media/emo/code/pensting/rip-core"

# 授权边界（MA-1 D2：非空即授权；sha256 → caller JOIN 在 rp-mcp 启动时解析
# ——吊销 = 七协作工具 fail-closed，目录 rip.* 零影响）。
export RP_MCP_TOKEN="$(cat "${REPO}/.rp-mcp-token")"

# 数据面（caller/api_key 注册库 = rp-admin 自动迁移至 026 的专用库；
# 生产 platform.db 零写——rp-mcp 两库只读打开）。
export RP_DB_PATH="${REPO}/rip-data/caller-registry.db"
export RP_RUN_DB="${REPO}/rip-data/caller-registry.db"
export RP_MIGRATIONS_DIR="${REPO}/migrations"
export RP_MANIFEST_DIRS="${REPO}/manifests/tools,${REPO}/containerfiles/rip-tool-webresearch,${REPO}/containerfiles/rip-tool-coreutils"
export RP_ARTIFACTS_DIR="${REPO}/rip-data/artifacts"
# 输入暂存根（native_rust document dispatch；Router 预写区，禁宿主绝对路径）。
export RP_DOC_INPUT_ROOT="${REPO}/rip-data/documents"

# 容器执行工作区根（PB-014 a 面：相对路径进 podman -v 会被当命名卷，
# "names must match [a-zA-Z0-9]..." 必炸；绝对化由调用面负责）。
export RP_WORKSPACES_ROOT="${REPO}/rip-data/workspaces"
mkdir -p "${RP_WORKSPACES_ROOT}"

# P5-9d：容器工具模板面（template_ref = rtis-poc:<id> → RTIS POC 落盘）。
# 缺这两项时 rip.security.nuclei 恒 FTL "no templates provided for scan"。
export RP_RTIS_POCS_ROOT="${REPO}/integrations/rtis/pocs"
export RP_RTIS_KB_DB="${REPO}/integrations/rtis/knowledge.db"

# kit 目录（F5 C-4 之后 core 不再有默认值，必须由部署方给）：
# 不设 = RTIS 只读源不激活（rp-agent / rp-context 都按「未安装」处理）。
export RIP_RTIS_DIR="${REPO}/integrations/rtis"

# 知识面（rp-kc donor-submit 经此 DSN；refinery V0001-V0010 自动入链）。
export RP_PG_DSN="postgres://postgres:pgselftest@127.0.0.1:5432/postgres"

# 派发子进程（rp-mcp 缺省 target/debug/ 相对 CWD——显式绝对路径防 CWD 漂移）。
export RP_AGENT_BIN="${REPO}/target/debug/rp-agent"
export RP_KC_BIN="${REPO}/target/debug/rp-kc"

# 宿主优先嵌入（系统软件包口径）：RIP_EMBED_HOST=1 时 embed worker 经宿主
# python3（onnxruntime 系统包）直跑容器同款 embed_tools.py 入口，跳过容器派发
# （镜像缺席/PyPI 离线场景；backend 由 worker 自报 onnx:bge-small-zh-v1.5）。
export RIP_EMBED_HOST=1
exec "${REPO}/target/debug/rp-mcp"
