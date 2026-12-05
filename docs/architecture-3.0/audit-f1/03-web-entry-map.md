# F1-a3 · React Web 入口清单（路由 → 后端 API）

Date: 2026-12-04
Git HEAD: `2ab9003c335c676cb95f0f4b68ba2e75c99cfa8c`

采集方式：Python 解析 `web/src/App.tsx` 的 `<Routes>` 块（正则 `<Route\b[^>]*?/?>`，`re.S` 跨行）+ 逐页 `grep -oE '"/api/[^"]*"|`/api/[^`]*`'` + 服务端静态路由字典正则 `^\s+"(/api/[^"]+)"\s*:\s*\w+` 交叉核对。所有数字为脚本一次跑出，不手工估算。

## 1. 数量口径（三种数，必须分开写，否则必然对不上）

| 口径 | 数量 | 说明 |
|---|---|---|
| `<Route` 字符串出现次数 | 40 | 含 `types.tsx` 等非路由用法，**不能作为路由数** |
| `<Routes>` 块内 `<Route>` 标签数 | **38** | = 1 Layout 包裹层 + 1 `index` + 35 个带 `path=` 的真实路径 + 1 个通配 `*` |
| **可导航页面** | **36** | 38 − Layout 1 − 通配 `*` 1。含 index 首页 |
| `web/src/routes/**/*.tsx` 文件数 | **41**（顶层 28 + `knowledge/` 1 + `research/` 12） | 其中 **36 个**被 App.tsx 引用为路由入口，另 5 个是 fallback / 共享组件 / 子视图 |

**结论：App.tsx 里有 36 个可导航页面，各用 1 个独立的页面组件；`web/src/routes/` 下 41 个 `.tsx` 里 36 个是路由入口。**

> 口径修正（2026-12-04 复核）：原稿把「38 − Layout 1 = 37」当可导航数，多算了 1 个通配重定向（`:221` 的 `<Navigate to="/" replace />` 不是页面）。统一为 **38 − 1 − 1 = 36**。

## 2. 完整路由表（38 条，按 App.tsx 出现顺序）

| # | 行 | path | 组件 | 后端 API |
|---|---|---|---|---|
| 1 | 172 | （无，Layout 包裹） | `Layout` | 无 |
| 2 | 173 | `index` | `OverviewPage` | `/api/overview`、`/api/runs?limit=5`、`/api/runtime?limit=5`、`/api/stats` |
| 3 | 174 | `projects` | `ProjectsPage` | `/api/projects`、`/api/projects?workspace_id=&limit=`、`/api/projects/:id`、`/api/projects/:id/assets`、`/api/projects/:id/tasks` |
| 4 | 175 | `knowledge` | `KnowledgePage` | `/api/knowledge`、`/api/knowledge?knowledge_id=`、`/api/knowledge_sources`、`/api/curated-pocs/search`、`/api/curated-pocs/summary`、`/api/curated-pocs/governance` |
| 5 | 176 | `documents` | `DocumentsPage` | `/api/documents`、`/api/documents/import` |
| 6 | 177 | `skills` | `SkillsPage` | `/api/skills`、`/api/skills/:id/body` |
| 7 | 178 | `tools` | `ToolCenterPage` | `/api/tools`、`/api/mcp-catalog` |
| 8 | 179 | `tools/:toolId` | `ToolDetailPage` | `/api/tools?tool_id=`、`/api/tool-runs` |
| 9 | 180 | `runs` | `RunsPage` | `/api/runs` |
| 10 | 181 | `runs/:runId` | `RunDetailPage` | `/api/runs?run_id=` |
| 11 | 182 | `traces` | `TracePage` | `/api/traces` |
| 12 | 183 | `runtime` | `RuntimePage` | `/api/runtime?limit=200` |
| 13 | 184 | `plugins` | `PluginsPage` | `/api/plugins`、`/api/plugins/trust-policy` |
| 14 | 185 | `plugins/:pluginId` | `PluginDetailPage` | `/api/plugins/:id`、`/api/plugins/trust-policy` |
| 15 | 186 | `research` | `ResearchPage` | `/api/overview`、`/api/stats`、`/api/runs` |
| 16 | 187 | `research/tasks` | `ResearchTasksPage` | `/api/tasks` |
| 17 | 188-191 | `research/tasks/:taskId` | `ResearchTaskDetailPage` | `/api/tasks`、`/api/runs` |
| 18 | 192 | `research/assets` | `ResearchAssetsPage` | `/api/research/assets`、`/api/research/assets/:id` |
| 19 | 193 | `research/knowledge` | `ResearchKnowledgePage` | `/api/knowledge` |
| 20 | 194 | `research/qrel-review` | `ResearchQrelReviewPage` | `/api/qrel-review`、`/api/qrel-review/batches`、`/api/retrieval-evaluation` |
| 21 | 195 | `research/plans` | `ResearchPlansPage` | `/api/research/plans`、`/api/research/plans/:id` |
| 22 | 196 | `research/evidence` | `ResearchEvidencePage` | `/api/research/evidence`、`/api/research/plans` |
| 23 | 197-200 | `research/evidence/:evidenceId` | `ResearchEvidenceDetailPage` | `/api/research/evidence/:id` |
| 24 | 201 | `research/coverage` | `ResearchCoveragePage` | `/api/research/coverage`、`/api/research/plans` |
| 25 | 202-205 | `research/reports` | `ResearchReportsPage` | `/api/research/reports`、`/api/research/report-tasks` |
| 26 | 206 | `agents` | `AgentsPage` | `/api/agents`、`/api/agent-runs` |
| 27 | 207 | `workflows` | `WorkflowsPage` | `/api/workflows`、`/api/workflow-runs` |
| 28 | 208 | `settings` | `SettingsPage` | 无（纯本地状态） |
| 29 | 210 | `settings/wsw-proxy` | `WswProxyPage` | `/api/wsw/proxy-status`、`/api/wsw/intercept-queue`、`/api/wsw/:action` |
| 30 | 211 | `settings/wsw-cert` | `WswCertPage` | `/api/wsw/ca-status`、`/api/wsw/ca/export`、`/api/wsw/ca/regenerate` |
| 31 | 213 | `websec/history` | `WswHistoryPage` | `/api/wsw/history`、`/api/wsw/history/:id`、`/api/wsw/history/:id/body`、`/api/wsw/history/:id/send-to-repeater` |
| 32 | 214 | `websec/repeater` | `WswRepeaterPage` | `/api/wsw/repeater/send`、`/cancel`、`/send-status`、`/tabs`、`/tabs/:id`、`/tabs/:id/close`、`/tabs/:id/restore`、`/tabs/:id/request`、`/api/wsw/history/:id/body` |
| 33 | 215 | `websec/passive` | `PassiveAuditPage` | `/api/wsw/passive/hits`、`/api/wsw/passive/rules` |
| 34 | 216 | `websec/websocket` | `WebSocketFramesPage` | `/api/wsw/ws/frames`、`/api/wsw/ws/frames/:id` |
| 35 | 217 | `websec/fuzzer` | `FuzzerJobsPage` | `/api/wsw/fuzz/jobs`、`/api/wsw/fuzz/jobs/:id`、`/api/wsw/fuzz/jobs/:id/cancel` |
| 36 | 218 | `websec/decoder` | `DecoderPage` | `/api/wsw/decode` |
| 37 | 219 | `websec/comparer` | `ComparerPage` | `/api/wsw/compare` |
| 38 | 221 | `*` | `Navigate`（重定向） | 无 |

## 3. 41 个 route 文件 ↔ 36 个页面组件的对应关系

**36 个可导航页面各用 1 个独立页面组件，没有任何页面组件被两个路由复用**（AST 实测：38 个 `<Route>` 里除 Layout 与通配外，36 个 `element` 指向 36 个 distinct 组件，动态段 `tools/:toolId`、`runs/:runId` 等复用同组件的两条路由在此口径下各算 1 个页面）。

原稿「9 个文件被两个以上路由复用」的结论**不成立，已撤回**。它把「页面文件内部再渲染子视图/着陆页」误当成「一个组件被多个路由复用」。实际情况是 5 个**不被路由直接引用**的文件：

| 文件 | 性质 |
|---|---|
| `routes/RouteFallback.tsx` | `App.tsx:5` import，作 `<Suspense>` 的 fallback，不是页面 |
| `routes/WorkspacePlaceholder.tsx` | 只剩 `ResearchPage.tsx:3` 的注释提及，**已废弃**，建议 F3 删除 |
| `routes/knowledge/KnowledgeReviewView.tsx` | `KnowledgePage` 的子视图，调 `/api/knowledge-cards`、`/api/feedback-candidates`、`/api/graph` |
| `routes/research/ResearchOverviewPage.tsx` | 被 `ResearchPage.tsx:6` import 并由 `:9` 渲染，是 `/research` 的**实际着陆页** |
| `routes/research/shared.tsx` | research 域共享组件/工具函数 |

> 归口提醒：`ResearchOverviewPage.tsx` 与 `KnowledgeReviewView.tsx` 是「路由入口 → 域内子页面」的两层结构，F3 划前端模块时要以**域**为单位（research 域含 12 个文件），不要以单个 `.tsx` 为模块边界。

## 4. 前后端交叉核对结果（a1 要求的"每个入口依赖的后端 API"必须可验证）

| 指标 | 数量 |
|---|---|
| 前端 distinct `/api/` 路径（去参数、去模板变量） | **64** |
| 服务端静态 GET 路由字典条数（`"/api/...": handler`） | **54** |
| 前端路径被静态字典**直接命中** | 45 |
| 经前缀/动态分发可解释 | 6 |
| 需逐个查证 | 13 → **全部查证通过，无死链** |
| **服务端有、前端未用** | **9** |

### 4.1 13 条"非直命中"的逐个查证结论

| 前端路径 | 服务端落点 | 结论 |
|---|---|---|
| `/api/tool-runs` | `rp_server.py:9586` `if parsed.path == "/api/tool-runs":`（POST 创建，`:9605` `send_json(tool_run_create(...), status=201)`） | ✅ **精确匹配、语义一致**：前端 `ToolDetailPage.tsx:148` 是 `apiSend("POST","/api/tool-runs",{...})` 提交一次运行，正是创建端点。**原稿判「语义不匹配、这是真缺陷」是误判，已撤回**（详见 §7 与 a4 的 V-12 撤回行）。 |
| `/api/qrel-review` | `rp_server.py:9076` `if parsed.path == "/api/qrel-review":` | ✅ 精确匹配（只是不在静态字典里，走 if 链） |
| `/api/qrel-review/batches` | `rp_server.py:9474` `startswith("/api/qrel-review")` + `:9082` `re.fullmatch(r"/api/qrel-review/batches/([^/]+)")` | ✅ 前缀分发 |
| `/api/wsw/compare` | `rp_server.py:7985` `POST /api/wsw/compare`；`:9499` wsw 前缀入口 | ✅ |
| `/api/wsw/decode` | `rp_server.py:7961` `POST /api/wsw/decode`；`:8107` `if rest == "decode"` | ✅ |
| `/api/wsw/repeater/send` | `rp_server.py:7364`；`:6694` `if rest == "repeater/send"` | ✅ |
| `/api/wsw/repeater/cancel` | `rp_server.py:7480`；`:6696` `if rest == "repeater/cancel"` | ✅ |
| `/api/wsw/ca/export` | `rp_server.py:6575` `if action == "ca/export"` ← `:6705` `return wsw_write(rest, body)` ← `:6676` `_wsw_post_route` | ✅ |
| `/api/wsw/ca/regenerate` | `rp_server.py:6590` `if action == "regenerate"` ← 同上链 | ✅ |
| `/api/overview の既存カウント` | **不是 API 路径**，是 `ui-resources.ts` 里的日文字符串字面量被正则误捕 | ✅ 误报 |
| `/api/stats unavailable` | 同上，`ui-resources.ts` 里的提示字符串 | ✅ 误报 |
| `/api/stats を利用できません` | 同上 | ✅ 误报 |
| `/api/stats 不可用` | 同上 | ✅ 误报 |

**真结论：64 条前端路径中，63 条后端有对应处理；第 64 条 `/api/tool-runs` 修正后也是精确匹配（POST 创建），语义一致。另有 4 条是正则误捕的非路径字面量，不计入 64。→ 前端调用的后端路径 100% 有对应处理，本期无前端-后端契约缺陷。**

### 4.2 服务端有、前端未用的 9 条

| 路径 | 性质 |
|---|---|
| `/api/metrics` | 进程内计数（requests/errors/average_latency_ms/status），**重启即清零，不是持久化指标** |
| `/api/resources` | 资源引擎读面，前端无入口 |
| `/api/review-batches`、`/api/review-batches/detail`、`/api/review-batches/export` | 审核批次三件套，前端只用了 `/api/qrel-review` |
| `/api/reviews` | 审核单条读面 |
| `/api/wsw/repeater/sends` | Repeater 发送列表（前端只用 `/send-status?send_id=`） |
| `/api/wsw/scan/providers` | 扫描三 adapter 契约面（`rp_server.py:8183`），前端无入口 |
| `/api/wsw/status` | WSW 总状态，前端用 `proxy-status` 代替 |

**这 9 条不是缺陷，是"后端能力已就绪、前端未接"。F3 判定前端模块边界时，这 9 条应作为"已有后端契约、缺 UI"的证据，不能算成前端遗漏。**

## 5. `web/src/workspaces.ts` 的性质（F3 的直接约束）

文件头注释（原文）：

> Workspace 是界面组织方式，不是领域对象

定义 12 个 `WorkspaceId`：`dashboard`、`projects`、`research`、`knowledge`、`tools`、`plugins`、`agents`、`workflows`、`runs`、`runtime`、`settings`、`websec`。

**这条注释是本仓最明确的一条架构声明：前端的 12 个分组不得被当作后端 12 个模块。** F3 划边界时，正确方向是「后端模块 → 前端 workspace 映射」，而不是反向。

## 6. 鉴权的实际情况（影响 a3 的"可访问性"判定）

- 服务端 `require_auth`（`rp_server.py:8962-8984`）对所有 `/api/` 做 Bearer 校验，失败统一 `401 unauthorized 缺少或无效的访问令牌`。
- 令牌来源优先级：`RP_AUTH_TOKEN` 环境变量 > `RP_AUTH_TOKEN_FILE` > 默认文件 `.rp-workbench-token`（`rp_server.py:317-335`）。
- 实测 `.rp-workbench-token` 存在，权限 `-rw------- emo emo 65`（600，符合要求），内容非空。
- **结论：36 个可导航页面对应的后端 API 全部要求鉴权；不存在匿名可读端点。F3 做前端模块划分时不需要考虑"匿名路径"这条边界。**

## 7. 复核更正（2026-12-04）

本节记录产品侧 changes_requested 触发的一轮逐条复算，**只改判定与口径，不改证据来源**：

| # | 原判 | 复核结论 | 复算依据 |
|---|---|---|---|
| 1 | 可导航叶子路由 37 个 | **36 个**。原数把通配重定向算成了页面 | `App.tsx:171-222` 内 38 个 `<Route>` = Layout 1 + index 1 + `path=` 35 + `*` 1 |
| 2 | 9 个 route 文件被两个以上路由复用 | **0 个复用**。36 个页面组件各不相同；41 个 `.tsx` 里 5 个不是路由入口（fallback / 废弃 / 子视图 / 着陆页 / 共享） | AST 提取 38 个 `element`，distinct 组件 36 |
| 3 | `/api/tool-runs` 语义不匹配，真缺陷 | **撤回**。前端是 POST 提交运行，后端 `rp_server.py:9586` 就是创建端点 | `ToolDetailPage.tsx:148` `apiSend("POST","/api/tool-runs",…)`；`:9605` `status=201` |
| 4 | 原引 `rp_server.py:9120-9123`/`:5045`/`:5057` | 行号全部作废，改用 `:9586`（POST 创建）/`:9123`（`startswith("/api/tool-runs/")` 单条状态）/`:9612`（`/cancel` 正则） | `grep -n "tool-runs" apps/server/rp_server.py` |
