# F1 产品侧独立复核与口径裁决（非作者评审）

> 卡片：REQ-2026-001-01 / t-9264498d ｜ 需求：REQ-2026-001（p1 功能点）
> 复核人：产品经理（非作者，作者=架构师）
> 复核时间：2026-12-04 ｜ Git HEAD：`2ab9003c335c676cb95f0f4b68ba2e75c99cfa8c`（与审计稿标注一致）
> 结论：**changes_requested** —— 数字底座可信，但有 **9 处**会误导下游的实质缺陷必须先修（D-1~D-3 阻断，D-4~D-6 中，D-7~D-9 低）

---

## 0. 复核方法

不复用作者的脚本与结论，全部重新执行只读命令：

| 复算项 | 命令 |
|---|---|
| crate 数 | `cargo metadata --offline --no-deps --format-version 1` → 自己数 packages |
| 迁移数 | `ls migrations/*.sql \| wc -l`、`ls migrations_pg/*.sql \| wc -l` |
| manifest | `ls manifests/tools/*.json \| wc -l` + 逐份 `json.load` 取 `id` 去重 |
| 数据库 | `sqlite3 "file:migrations/platform.db?mode=ro"` 只读，不写 |
| 注册断层 | `./target/debug/rp-tool reconcile --db migrations/platform.db --manifest-dirs manifests/tools` |
| 依赖方向 | 自建正常依赖图做可达性判定（判断 dev 边是否真反向） |
| 路由 | `re.findall(r'<Route\b[^>]*>', 块)` 解析，不靠 `grep -c` |
| worker 能力 | 逐文件读 `CAPABILITIES = [...]` 字面量长度 |

---

## 1. 复算一致的部分（13 项，架构师的数字可信）

| 指标 | 架构师 | 我的复算 | 判定 |
|---|---|---|---|
| cargo package | 29 | 29 | ✅ |
| SQLite 迁移 | 34（最新 `034_knowledge_source_rights.sql`） | 34 | ✅ |
| PG 迁移 | 25 | `migrations_pg/*.sql` = 25 | ✅ |
| manifest 文件 | 50 JSON + 22 YAML + 1 .bak = 73 | 73 | ✅ |
| manifest 唯一 id | 51 | 51（72 去重后） | ✅ |
| runtime 分布 | native_rust 29 / python_worker 20 / podman_host 2 | 完全一致 | ✅ |
| `tool_run` 行数 | 7 | 7 | ✅ |
| `tool_run` 耗时明细 | 7398/7524/7774、183/200/246/169 | 逐条一致 | ✅ |
| `knowledge` / `evidence` / `research_task` / `skill` / `schema_version` | 46 / 700 / 42 / 125 / 34 | 完全一致 | ✅ |
| `agent_run` / `artifact` / `knowledge_ingest` / `wsw_exchange` | 0 | 0 | ✅ |
| `knowledge` 表无耗时列 | 无 | `PRAGMA table_info` 确认无 `*_ms` 类列 | ✅ |
| `/api/metrics` 进程内 dict | `rp_server.py:286-312` | 行号与代码逐字吻合 | ✅ |
| V-01 intel-db 正常依赖 7 个上层引擎 | `crates/intel-db/Cargo.toml:9-36` | 确认，且确认是 `[dependencies]` 不是 `[dev-dependencies]` | ✅ |
| V-07 未注册 49 | 49 | `reconcile` 输出 `unregistered_count: 49`，warn 行数 49 | ✅ |
| dev-dep 环 tool-engine ↔ runtime-gateway | 是 dev 环，不是真环 | 可达性判定：4 条 dev 边中**仅此 1 条**真反向 | ✅ |

**结论：审计稿的"数字底座"经独立复算无一处造假，可以放心引用。问题全部集中在「口径表述」与「以下游可用性为标准的判定」上。**

---

## 2. 必须修的 9 处实质缺陷

### D-1（阻断）`a1` 仍写着「tls_inspect 是孤儿」，与同批 `a2`/`a4` 直接矛盾

- `01-module-inventory.md:81`：`0（无 manifest 引用）` / `**孤儿：manifest 指向不存在的能力**`
- `02-rust-python-division.md:112`：`tls_inspect_worker.py **不是孤儿**`
- `04-dependency-graph.md:222`：`V-11 ~~孤儿~~ **撤回**`

**同一批交付物对同一事实给出两个相反结论，且 `a1` 是清单主稿（a1 是 F2 建模块表的直接来源）。下游按 `a1` 建表就会给一个合法工具打上"孤儿"标签。**

叠加第二个独立错误：该行 `capability 数为 0` 的理由写作"无 manifest 引用"。实测 `manifests/tools/rip.http.tls_inspect.yaml` 第 12 行 `worker_name: "tls_inspect-worker"`，manifest **确实引用了**它；`CAPABILITIES = []`（`workers/python/tls_inspect_worker.py:33`）是 **worker 侧没声明能力列表**，与"有没有 manifest 引用"是两件事。

要求：`a1:81` 按 `a2:112` 的口径改写，删掉"孤儿"，并把"capability 数=0"的原因改成"worker 未声明 CAPABILITIES 列表（:33），能力由 manifest input/output schema 承担"。

### D-2（阻断）`a1` 的「capability 数」列 8 行里 6 行与代码不符

逐文件读 `CAPABILITIES = [...]` 字面量长度：

| worker | a1 写的 | 实测列表长度 | 判定 |
|---|---|---|---|
| `catalog_worker` | 1 | `["knowledge.catalog.extract.md", "...html"]` = **2** | ❌ |
| `embedding_worker` | 1 | `embed.hashing-ngram-v1 / dim-256 / bge-small-zh-v1.5 / dim-512 / batch` = **5** | ❌ |
| `evaluation_worker` | 1 | `evaluate.knowledge / rules.external-json / suggest.candidate-reject` = **3** | ❌ |
| `extension_audit_worker` | 1 | 1 | ✅ |
| `parsing_worker` | 1 | `parse.markdown / text / html / stats.tokens` = **4** | ❌ |
| `stix_decoder_worker` | 1 | `[]` = **0** | ❌ |
| `stix_interop_worker` | 1 | 2 | ❌ |
| `tls_inspect_worker` | 0 | `[]` = 0 | ✅（理由需按 D-1 改） |

**这一列的口径从未写明**：如果是"CAPABILITIES 列表长度"，6 行错；如果是"被几个 manifest 引用"，那整列数值与列名不符（引用数我实测是 1~2）。F2 要按"一个 worker 一个职责"判粒度，这一列是唯一输入，错 6 行会直接推出错误结论。

要求：把列拆成两列——`CAPABILITIES 条数`（写实测列表长度）与 `被 manifest 引用数`（写 grep 结果），并在表下注明取值命令。

### D-3（阻断）V-12「/api/tool-runs 集合语义不匹配」不成立于现行代码

- `03-web-entry-map.md:4.1` 与 `04-dependency-graph.md` V-12 均判为"真缺陷：前端拿 `/api/tool-runs` 当集合列表用"。

实测全仓 `grep -rn '"/api/tool-runs' web/src/` **只有 1 处**：
- `web/src/routes/ToolDetailPage.tsx:148` —— `apiSend(... "POST", "/api/tool-runs", {...})`，是**提交一次运行**，不是集合 GET。

而真正的运行列表走的是另一条路：
- `web/src/routes/RunsPage.tsx:8` 注释与实现：列表用 `/api/runs`，后端 `apps/server/rp_server.py:8853` `"/api/runs": handle_runs` **确实存在**；
- `web/src/components/Layout.tsx:236-240` 的 `selectedTaskRuns` / `selectedToolRuns` / `selectedRun` 也全部用 `/api/runs`。

**结论：前端没有任何地方把 `/api/tool-runs` 当集合 GET 用；后端 `POST /api/tool-runs`（创建，`rp_server.py:9586`）与 `GET /api/tool-runs/<id>`（详情，`:9123`）职责清晰。V-12 是误判。**

要求：撤下 V-12（照 V-11 的先例保留撤回痕迹），并在 `03 §4.1` 交错表里把这行改判为"✅ 精确匹配 POST 创建端点"。**这条必须撤，否则 F2/F4 会去修一个不存在的缺陷，或者被静态检查固化成一个假规则。**

### D-4 V-10 绝对路径污染的计数与范围不精确（该项严重度=高，会被排进迁移工作量）

`04` 写「`manifests/tools/*.json` 4 处」。实测 `/home/emo/rt3-target` 出现在 **4 个文件 / 6 行**（`rip.knowledge.document.fetch.json:154`、同名 `.yaml:105`、`rip.wsw.browser.json:11,198`、同名 `.yaml:16,109`），其中 `.yaml:16` 与 `.json:11` 是**运行时真正读取的 `binary` 字段**（会把工具指向仓库外的产物），其余是 provenance 说明文字。

另有 **2 个文件**含同类宿主绝对路径但性质不同、未被计入：
- `rip.security.semgrep.python.json:110` `source_path: /home/emo/.local/share/uv/tools/semgrep/bin/semgrep`
- `rip.net.nuclei.json:8,17` 模板库钉死 `/home/emo/.local/share/nuclei/nuclei-templates`（其 description 已说明"native 执行 HOME 被钉到任务工作区，默认目录不可见"，属**有意设计**）

要求：把"4 处"改为分三类的精确清单——①**运行时字段污染（必修）**2 处 `binary`；②provenance 文字（可读性，低）；③宿主依赖型路径（nuclei/semgrep，有意设计，需在 F2 定"宿主能力目录白名单"时显式裁决）。混在一起会把 2 行必修改成 6 行都改。

### D-5 V-05「等 4 处」与实测不符，且 V-02 作为"非违规"却留在违规表里

- **V-05**：`04 §2.2` 表格本身写对了（1 条真反向 + 3 条不构成环），但违规总表 V-05 位置写「`crates/tool-engine/Cargo.toml:21-24` **等 4 处**」，会被读成 4 处反向边。实测：5 个 crate 有 `[dev-dependencies]` 段（`context-broker` 的是**空段**），其中构成真反向的只有 `tool-engine → runtime-gateway` **1 处**。
- **V-02**：总表严重度标"中"，但 §7 给 F2 第 6 条又写「`unified-search` 依赖 `intel-db` **不是设计错误**」。交付索引里也写「判为职责定义**非违规**=中」。**"非违规"却按"中"度进违规总表，F4 做静态检查时会把它写成规则。** 要么升级为"观察项"移出违规表，要么给出"为什么仍算违规"的判据。

### D-6 路由数 37 的自洽性（a1/a3 共用数字）

`a3` 自己写了「38 个 `<Route>` 标签，其中 1 个是 `Layout` 包裹层、1 个是通配 `*`，可导航叶子路由 **37** 个」——**它点了两个例外却只减了一个**。

我用 AST 解析 `<Routes>` 块：38 个标签 = `Layout`(1) + `index`(1) + `path=`(35) + 通配 `*`(1，`App.tsx:221` 重定向到 `/`)。**可导航页面 = 38 − 1 Layout − 1 通配 = 36**（含 `index`）。

要求：`a1`/`a3` 统一改成 36，或明确写"37 = 38 − Layout，含 1 个通配重定向（非导航目标）"。F3 划前端边界时这个数会被当成分母。

### D-7（低）`a5` 表定义行号偏大 `005_tool_contract.sql:34-77`

`tool_run` 表定义实际是 **34-65 行**（`);` 在 65），67-70 是索引；**77 行落在 `artifact` 表的注释块里**。引用 `:34-77` 会让人以为 `artifact` 字段也属于 `tool_run`。

### D-8（中）`a2 §3.3` 的 native_rust binary 分布「11/5/4」与实测 21/3/4 差一倍

`02-rust-python-division.md:105` 写「29 个 `native_rust` 工具里，**11 个指向宿主机 `/usr/bin/*`**（7z, hashcat, magick, tesseract, soffice, pdfinfo, pdftotext, ffmpeg, ffprobe, nmap, masscan, naabu, nuclei, dnsx, katana, subfinder, **frida**…），**5 个指向仓库内 `target/{debug,release}/`**，**4 个指向 `tools/host-wrappers/*.sh`**」。

逐份读取 29 个 `native_rust` manifest 的 `runtime.binary` 实测：

| 归类 | 实测 | a2 写的 |
|---|---|---|
| `/usr/bin/*` | **21 个 manifest（20 个唯一 binary，`/usr/bin/7z` 被 `rip.archive.extract` 与 `rip.archive.list` 共用）** | 11 |
| 仓库内 `target/{debug,release}/` | **3**（`rp-knowledge-fetch` / `rp-plugin` / `rip-semgrep-guard`） | 5 |
| `tools/host-wrappers/*.sh` | **4**（dirsearch / nikto / sqlmap / zap-baseline） | 4 ✅ |
| 仓库外 `/home/emo/rt3-target/` | **1**（`rp-wsw-browser`） | 未计 |

两个独立错误：

1. **`/usr/bin` 从 11 改成 21**。这不是四舍五入，是漏了 10 个（`hydra`/`trivy`/`ffuf`/`gobuster`/`dnsx`/`katana`/`subfinder`/`7z` 两份/`magick`/`nuclei`）。**F2 要按「Host Software First」盘宿主外部依赖，`11` 会让它少盘一半。**
2. **`frida` 被列进 native_rust 举例是错的**：`frida` 只出现在 `tool` 表的历史脏行里，**没有任何 manifest 以 frida 为 binary**。这是把 DB 脏数据当 manifest 证据。
3. 反过来 `target/` 从 5 改成 3：多算的 2 个是把仓库外 `rt3-target` 与 `host-wrappers` 混进去了。

要求：按上表四类重写 §3.3，并注明「7z 一份 binary 被两个 capability 共用，故 binary 唯一数 28 < manifest 数 29」。

### D-9（低）交付索引的 a1 行数三处互相矛盾

交付索引（`a1-6a23` 正文）的表格写 `01-module-inventory.md | 130 行`；卡上 `a1` 清单 note 与作者首条评论写 `114 行`；**磁盘实测 122 行**（后续 Memory / 源码规模 / 措辞修正后增长）。

行数不是验收项，但索引是下游第一眼看的表。要求：交付索引改为「122 行（截至 2026-12-04 复核）」，或干脆删掉行数列改指 `wc -l` 自取。同理 a5 索引写 306 行、实测 306 ✅；a1 是唯一错的。

---

## 3. 两个 PRD 遗留口径的裁决（架构师 @产品经理 明确要求）

### 裁决一：「基线清单」—— 认可分阶段补齐，但必须给"零数据"定性

**裁决：采纳 `a5 §5` 的 P1–P5 五阶段，并追加一条硬约束。**

理由：`a5` 的核心判断「当前只有 `tool_run` 7 行有耗时，硬把这 7 条说成基线指标是造假」完全成立，我复算确认（`agent_run`/`artifact`/`knowledge_ingest`/`wsw_*` 全 0 行，`knowledge` 表无耗时列）。产品侧不接受"先编一个数把 KPI 填上"。

追加约束（写进 F2 的验收条件）：

| 链路 | 状态 | 本期必须产出 | **禁止** |
|---|---|---|---|
| C2 工具执行 | 7 行 | 明细快照（已交付） | 出 P95 分位（样本 7 < 30） |
| C1 研究任务 | 0 行 | `blocked: 无采集点` 的显式记录 | 写任何耗时数字 |
| C3 知识检索 | 无字段 | schema 加列/加表的提案 | 写"检索 P95 = X" |
| C5/C6 WSW | 0 行 | `ALTER` 补耗时列的提案 | 用会话数推算耗时 |

**并且：`a5 §5` 的 P4（把 `parameters` 写进基准报告，3 行）必须排在 P1 之前做**——我认可作者的理由，并把它升级为硬门槛：**P4 未完成前，任何"性能提升/下降"的结论一律不予验收。** 这是 `a5 §3.4` 实测噪声 44%~45% 的直接推论（同参数复跑 `rows_per_second` 111,111→160,000、`p95_ms` 0.132→0.192），我把这条从"建议"提升为"验收条件"。

### 裁决二：「关键链路」6 条 —— 认可，但补一条准入判据与一条排除项

**裁决：采纳 C1–C6 六条。**

作者给的判定标准是「用户可感知 + 跨越 ≥2 个 crate + 有持久化落点」，我复算后认可这个标准能自洽地筛出这 6 条。产品侧补充三条：

1. **准入判据补一句**："落点在 `platform.db` 或可持久化表"，否则 `/api/metrics` 这种进程内 dict 会被当成链路终点（`a5 §2.1` 已排除，但判据没写）。
2. **C2 的口径要写清是"单次工具执行"不含排队**：`duration_ms` 是执行耗时，`created_at→started_at` 才是排队；两者不能合成一个"工具耗时"对外报（`a5 §2.2` 的 SQL 已分开算 `queue_wait_ms`，但没在链路定义里点明）。
3. **排除项显式化**：`/api/metrics`、`health_state` 字段（`tool` 表里有 `degraded`/`unknown` 脏值）、`hit_count`（是计数不是耗时）三者不得作为任何链路的基线来源。

**关于 6 条之外**：我注意到 `tool` 表 22 行里有 20 行是历史遗留的非 manifest 条目（`chisel`/`frida`/`frpc`/`fscan`/`gogo`/`jadx`/`node`/`python3`/`rtis.py`/`rtis_kb（node 桥）`/`rtis_mcp.mjs`/`suo5`/`knowledge.db` 等，其中 `knowledge.db` 明显是误登记），且 `health_state` 存在 `degraded`/`unknown` 脏值。这与 V-07 是同一问题的两面（**新工具进不来 + 老脏行出不去**）。**不新增链路，但要求 F2 在 tool 注册表设计时把"存量 20 行脏数据的迁移/下线"作为一个显式交付项**，否则注册表永远是 51 个 manifest 对 22 行表、其中 20 行对不上。

---

## 4. 给下一棒（架构师）的三句话

1. **数字不用重算，全部可信**；要改的是 9 处表述与判定，不是重做审计。按优先级：D-1（`a1:81` 孤儿表述）、D-2（`a1` capability 列拆成"CAPABILITIES 条数"+"被 manifest 引用数"）、D-3（撤 V-12）、D-8（`a2 §3.3` 的 `11/5/4` 改 `21/3/4` 并删掉 frida），这四条是阻断级——前三条会直接产出错误的模块表/违规规则，D-8 会让 F2 少盘一半宿主依赖。其余五条是精度与自洽性问题。
2. **`a2`/`a4` 已经把 `a1` 的错修正过了，是 `a1` 没同步**：修完请在 `a1` 顶部加一行"本稿已按 `a2:112`/`a4:222` 修订 tls_inspect 判定"，避免第三个人再踩。
3. **改完把 `design.status` 重新提交评审**；a6 我不会在缺陷未修时勾，这一条留给非作者评审通过后才成立。

---

## 5. 本次未做的事（边界声明）

- 未修改任何一份审计稿正文（作者交付物，产品不越界改）；
- 未改动任何源码、未写任何生产库（`sqlite3` 全程 `?mode=ro`）；
- 未替架构师做 V-01 拆分方案的技术选型（那是 F2 的事）；
- 未勾 a6、未下 `approved`。

---

## 6. 复核工具（可重跑，不依赖本文档）

本裁决的每一条数字都由 `verify/f1_acceptance_probe.py` 在卡上以 shell 用例形式跑过，7/7 通过：

```bash
python3 docs/architecture-3.0/audit-f1/verify/f1_acceptance_probe.py {a1|a2|a3|a4|a5|a6|c-history}
# exit 0 = 通过，exit 1 = 不通过（stderr 打印具体缺项）
```

**这套探针与作者的 `independent_verify.py` 方法不同源**：crate 数用 `glob crates/*/Cargo.toml` 而不是 `cargo metadata`；路由用 `re.findall(r"<Route\b[^>]*>")` 解析 `<Routes>` 块而不是 grep 计数；DB 走 `sqlite3.connect("file:...?mode=ro", uri=True)`。

**判别力已用负控验证**（把文档拷到 `/tmp/f1neg` 篡改、跑探针、再复原）：删掉 1 个 crate 名 → `a1` 变红；删掉 1 个 capability → `a2` 变红；删掉 API 交叉核对段 → `a3` 变红；把 `Cargo.toml:9-36` 抹成 `Cargo.toml` → `a4` 变红（缺 file:line）；把 `C6` 全文改 `C9` → `a5` 变红；删掉 `### D-9` → `a6` 变红；把 `推翻` 改词 → `c-history` 变红。复原后 7 项全部回绿，证明不是真空绿。

**注意**：`a6` 这条用例只断言"裁决记录本身完整"（九个缺陷条目齐全、结论是 `changes_requested`、两个口径有定案、署名非作者），**不等于 a6 通过**。a6 的语义是"上述产出经架构负责人评审通过"，要等 D-1~D-9 修完、`design.status=approved` 才成立——届时这条探针的判据需要同步升级为读 `design.status`。
