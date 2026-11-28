# ZCode 注册 MCP 客户端全功能面实测报告（2026-11-28）

## 结论

**PASS。** RIP MCP 服务器（ZCode `mcp.servers.rp` = `apps/server/rp_mcp_launch.sh`
stdio 连接器）在本会话（ZCode CLI 真实 MCP 客户端）逐面驱动：注册面 30 工具、
20 能力工具全部可达，执行/知识/摄取/协作/子任务五域端到端 SUCCEEDED。

## 面矩阵（全部经 `mcp__rp__*` 真实客户端调用）

| 面 | 调用 | 结果 |
|---|---|---|
| 注册面 | rip.list_tools | 30 registry 工具全露（doc/kb/media/security/evidence/ops/web/browser，ACTIVE/VALIDATED） |
| Schema 面 | rip.get_tool_schema(rip.kb.rtis) | input/output schema 完整返回 |
| 执行面 | rip.run_tool(rip.kb.rtis q=DVWA) | SUCCEEDED：rn-d62cb9a5，python worker 184ms，evidence ev-ce9b52bd + artifact art-709edcd8 sha256 对账 |
| 运行面 | rip.get_run_status | 状态/artifact/evidence 三表对账一致 |
| 知识面 | rip.submit_knowledge_candidate | 严格 envelope 受理 → kc-18ec3d382bf9 CANDIDATE |
| 知识面 | rip.get_knowledge_detail / list_review_queue | 详情（含 envelope/审核日志）与队列复得 |
| 知识面 | rip.review_knowledge_candidate reject | REJECTED 落账；REJECTED→CANDIDATE 转移矩阵拒绝（fail-closed） |
| 知识面 | rip.search_knowledge | 人工 approve 后 bm25 复得（score 3.109） |
| 供体面 | rip.contribute_knowledge | CANDIDATE 收据（kc-18ec3d3db6f3） |
| 摄取面 | rip.submit_knowledge_ingestion | CVE/CWE 文档 → REVIEW_PENDING + 2 候选 |
| 摄取面 | rip.get_knowledge_ingestion_status / candidate | 状态复得；有界证据读（CVE-2024-3094 匹配坐标 + untrusted 标记） |
| 协作面 | rip.claim_task（创建+CAS 领取）/ complete_claim | claimable→claimed→completed（result_json 持久） |
| 邮箱面 | rip.send_message / rip.fetch_messages | mam- 收据 → 未读投递（delivered_at 首拉落痕） |
| 子任务面 | rip.run_subtask / get_subtask_status | 全链 SUCCEEDED：arn-32038110，keyword planner→python worker→evidence 固化 |

## 本轮发现并修复

1. **协作面 caller 库漂移（部署缺陷）**：collab 校验 caller 用 RP_RUN_DB，caller
   注册表在 RP_DB_PATH，launch 脚本两库分离 → "unknown or revoked"。修复：
   launch 脚本 RP_RUN_DB 统一到 caller-registry.db（单一 caller 事实源），运行中
   进程以 caller 行镜像立即恢复。
2. **环境恢复**：rip-pg17 知识面 PG 此前清理后重建（配方入记忆）；重建容器
   POSTGRES_PASSWORD=pgselftest 与连接器 RP_PG_DSN 一致（代码缺省密码 postgres
   仅是裸 CLI 回退，带 RP_PG_DSN 即一致）。
3. 供体 caller 署名实证：审核日志 reviewer=caller-dsh-main（token→api_key JOIN
   caller 解析全链）。

## 边界（如实）

- rip.run_tool 执行的容器面工具（rip.http.inspect 等 podman_host 运行时）未在本
  轮 ZCode 面重复（python worker 面已证派发链）；容器面已在
  `selftest_mcp_full_surface.sh` 32/32 与 PB-008 演练覆盖。
- MCP approve 保持恒拒（设计边界，非缺陷）；人工审批面 = rp-kc review。

## 复现

```bash
cd /media/emo/code/pensting/research-platform
podman run -d --name rip-pg17 -e POSTGRES_PASSWORD=pgselftest -p 127.0.0.1:5432:5432 \
  localhost/rip-pg17:latest@sha256:229189e4c66a2eb8ddd1fcf4bc08ee4726cacd8aee7445ec3c6f1499a357ef45
# ZCode 会话内直接调用 mcp__rp__* 工具族（search/submit/review/claim/run_tool/…）
```
