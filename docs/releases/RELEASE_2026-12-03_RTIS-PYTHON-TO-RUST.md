# RELEASE 2026-12-03：RTIS Python 面整体移植为 Rust

## 0. 元信息

| 项 | 值 |
|---|---|
| 批次 | RTIS Python → Rust 全量移植（承 2026-12-02 七缺陷批） |
| 日期 | 2026-12-03 |
| HEAD（本批前） | `9c2040da`（master） |
| 影响面 | `crates/rtis-kit`（新）、`crates/rtis-search`（新增 util/kmeta 冻结语义）、`integrations/rtis`（13 个 .py 删除）、`scripts/` 两个 worker、4 个 manifest、3 处调用方 |
| 用户指令 | ①优先成熟库、不手写；②`integrations/rtis` 的 Python 全部改 Rust；③「完成 python 转 rust 的全部内容」 |

## 1. 为什么换

`integrations/rtis` 原有 13 个 Python 文件 4880 行，承担四件事：知识库 CLI 与写入唯一实现
（`rt.py` 1296 行）、任务编排（`rtis.py` 1667 行）、ERI 网关与影子对照（`eri_adapter.py` 281 +
`shadow_compare.py` 178）、curation 五脚本（1130 行）。

问题不是「Python 不好」，而是这份代码要同时满足三条已经在别的批次里立住的要求：离线
vendor 构建、单一事实源、以及可被 Rust 平台服务直接调用（`crates/context-broker` 与
`crates/plugin-runtime` 都在 spawn 子进程读它）。Python 面意味着每次调用都要跨解释器、
跨 `sys.path`、跨 `-I` 隔离做一次协议握手；`eri_adapter.py` 的 `run_with_retry` 与
`rt.py` 的 `_fts_ranked` 都是在这个缝上写的兜底逻辑。

移植后同一个动作是一次进程内调用（同 crate）或一次二进制 spawn，参数与输出口径逐字不变。

## 2. 交付物

### 2.1 新 crate `crates/rtis-kit`（约 8400 行 Rust）

| 模块 | 对应原文件 | 行数 | 说明 |
|---|---|---|---|
| `src/poc.rs` | `rt.py` 数据面 | ~900 | `POC_COLS`/`SEARCH_COLS`/`LIKE_COLS`/`CATEGORIES`/`KINDS`/`slugify`/`fts_ranked`/`add_poc`/`update_poc`/`use_poc`/`kb_stats` |
| `src/skill.rs` | `rt.py` 技能面 | ~150 | frontmatter 解析、`list_skills`/`get_skill` |
| `src/bin/rt.rs` | `rt.py` CLI + MCP | ~430 | 子命令 + `mcp` stdio 循环，7 个 MCP 工具定义逐字复制 |
| `src/task.rs` | `rtis.py` | ~3400 | 状态机/画像/门禁/路由/交接/技能推荐/工具注册表/AAR/T1-T14/角色同步/CLI |
| `src/bin/rtis_task.rs` | — | ~15 | `rtis-task` 入口 |
| `src/eri.rs` | `eri_adapter.py` | ~660 | `CJK_BRIDGE` 18 组、`derive_keywords`、`bridge_gate` 三态回落、审计 JSONL |
| `src/shadow.rs` | `shadow_compare.py` | ~380 | 三条历史画像、`diff_review` 归因、`classify` |
| `src/curation.rs` | `curation/*.py` 5 个 | ~1960 | import-skills / link-skills（55 条边）/ 三个 poc_assessment 校验器 / validate-overlay / search-overlay / **apply-overlay** |
| `src/paths.rs` / `src/proc.rs` | 各脚本的路径与子进程 | ~280 | `kit_home` 解析、带超时与 stdin 的子进程执行 |

### 2.2 `crates/rtis-search` 的两处补强

- `util.rs`：`now_iso_ms`/`now_iso_secs`/`format_iso`（手写 UTC 分解 + 闰年单测）、`py_json`（Python
  `json.dumps` 的 `", "`/`": "` 分隔符）、`py_json_ordered`（按给定键序拼对象）、CJK 双宽
  `display_width`/`pad_width`/`temp_path`。
- `kmeta.rs`：抽出 `sync_one` 作为**唯一**实现（此前 `rtis-search` 与 `rtis-kit` 各拼一份回执，
  分叉表现是「库里都对，但某个调用方少一个字段」）；新增 `FROZEN_BASIS = "curated_overlay"`，
  人工审阅过的行不参与自动同步。

### 2.3 删除的 Python（13 个，4880 行）

`rtis.py` `rt.py` `eri_adapter.py` `shadow_compare.py` `curation/{import_skills,link_skills,
poc_assessment,search_overlay,validate_overlay,test_poc_assessment}.py`
`tests/{test_eri_adapter,test_rtis_regression,test_task_ids}.py`

备份：`/tmp/py-backup/rtis-py-*.tar.gz`（会话临时，不可依赖）；仓库历史可 `git show` 取回。

### 2.4 调用方切换

| 位置 | 改动 |
|---|---|
| `integrations/rtis/rtis_mcp.mjs` | `RT`/`RTIS_PY` → `findBin('rt','RTIS_RT_BIN')` / `findBin('rtis-task','RTIS_TASK_BIN')`；`spawn(python3, [script,...])` → `spawn(bin, args)` |
| `crates/context-broker/src/sources/rtis.rs` | 新增 `resolve_rt_bin`（`RTIS_RT_BIN` → `kit_dir/rt` → 上溯 `target/{release,debug}/rt`）；args 去掉 `-I rt.py`；注入 `RT_HOME` |
| `crates/context-broker/tests/rtis_source.rs` | 假载具由 python `rt.py` 换成 POSIX sh 的 `rt`，判据（超时/非零/坏 JSON/正常）一字未改 |
| `scripts/rtis_kb_worker.py` | cli 面 spawn `rt` 二进制 + `RT_HOME`，找不到直接 `InvalidParams`（不回落到已删除的脚本） |
| `scripts/rip_cli_worker.py` | 新增 `--bin <name>` 模式（子进程 `[<name>, *args]`），仍保留 python 文件/模块模式 |
| `manifests/tools/rip.kb.eri.{json,yaml}` | `command` 改为 `… --bin rtis-eri`；`source_path` → `crates/rtis-kit/src/eri.rs` |
| `manifests/tools/rip.kb.rtis.{json,yaml}` | 文案与 `source_path` 改指 `crates/rtis-kit/src/poc.rs`；`tested` 换成移植后的实跑回显 |
| `apps/server/selftest_poc_search.sh` | `python3 curation/validate_overlay.py` → `target/debug/rtis-curate validate-overlay` |
| `apps/server/selftest_wsw7.sh` | RTIS 分面守卫从 `-f integrations/rtis/rt.py` → `-x target/debug/rt` |
| `crates/agent-engine/src/bin/rp-agent.rs` / `crates/context-broker/src/bin/rp-context.rs` | 挂载判据从 `rt.py` 存在 → `resolve_rt_bin(...).is_some()` |
| `integrations/rtis/README.md` / `AGENTS.md` | 用法与文件表改指 Rust 二进制 |

## 3. 移植方法：oracle 先行，逐字段比对

每个单元都按「同一输入喂两边、规范化后逐字段比」的方式收口，不是「编译过了就算移植完」。
规范化规则三条，写进每个 harness：

1. **JSON 比语义**（键排序、时间戳归一、夹具根路径归一、任务 id 归一）。
2. **给人看的文本比字节**（表格、`FAIL:`/`ERROR:` 文案、YAML）；argparse 的 usage 段除外——
   那是纯装饰且按终端宽度折行。
3. **错误路径比 `rc` + 规范化后的 stderr**。

| harness | 覆盖 | 结果 |
|---|---|---|
| `/tmp/rt_diff.py` | `poc search`（7 种过滤 × JSON/文本）、`poc get`、`kb stats`、`skill list/get` | 19 / 19 |
| `/tmp/rt_write_diff.py` | `add`/重复 add/`update`/`use`/非法 category/update 不存在；两边各一份 DB 副本，比 stdout + `poc` 行 + `k_meta` 行 + 落盘文件名 | 6 / 6 |
| `/tmp/rt_mcp_diff.py` | 17 帧 JSON-RPC（initialize/notifications/tools list/7 个工具各一次/prompts/resources/ping/bogus method） | 17 / 17 |
| `/tmp/task_diff.py` | 30 例：task 全生命周期、profile、gate、knowledge、route、handoff、aar、outstanding、skills、tools、sync-roles、T8、两类非法子命令 | 30 / 30 |
| `/tmp/cur_diff.py` | `validate_overlay` 32 个规则级案例（临时改真 overlay 再还原） | 32 / 32 |
| `/tmp/cur2_diff.py` | `import-skills --dry-run` 全量 125 行逐字节 + `link-skills --dry` + `search-overlay` 8 种过滤 | 10 / 10 |
| `/tmp/cur3_diff.py` | 真写：两侧各一份 DB 副本 + skills 软链，比回执与库终态 | 2 / 2 |
| `/tmp/oracle/compare.py` | `eri bridge-gate` 四样本 × rp/legacy/auto + 两侧都缺 | 13 / 13（argv 逐字节一致） |
| `/tmp/oracle/cmp_shadow.py` | `shadow` report 与 stdout | 完全一致（除 `generated_at`） |

**这些 harness 在 Python 删除后已不可重跑**（它们 spawn 的是被删掉的脚本）。这是移植完成
的必然结果，不是遗漏：校验证据的时点是移植当刻，产物是 13 个 Rust 单测文件与 60 + 60 个
库级单测。留档在本文第 3 节。

## 4. 移植中抓到的真缺陷（都不是「编译错误」，是语义错）

1. **`FTS5` 列值恒为 `TEXT`**：`r.get::<_, i64>(0)` 报 `Invalid column type Text`，`fts_ranked`
   整条失败并**静默降级 LIKE**——症状是排序从 bm25 变成插入序，结果集看着「对」。原 Python
   拿字符串当 dict 键查不到、靠「查不到就用序号」的兜底仍保持了 bm25 顺序，所以这个坑只有
   真跑才看得见。
2. **`compact_query` 不是滑窗**：原实现是 `range(0, len-3, 4)` 的 4 字分块（7 字只出 1 块）。
   我第一版写成逐字滑窗，属于「顺手改进」——已回退并写进单测注释，因为改它会改变门禁拿到
   的查询集、分数口径整体漂移。
3. **`kit_home()` 被同名目录误命中**：`/media/emo/code/pensting/pocs` 是个无关目录，只判
   `pocs/` 存在就会把仓库外当 kit 根，所有命令报「知识库不存在」。改为「有 `knowledge.db`
   或（有 `pocs/` 且有 `skills/`）」。
4. **`norm()` 对不存在路径回退原样**：`root.join("../../etc/passwd")` 的字符串前缀仍是 root，
   越界检查整条失效（报 `does not exist` 而不是 `escapes repository`）。改为词法折 `.`/`..`。
5. **`proc::run` 没有 stdin**：`kb()` 从未把请求送进知识桥（`payload` 未使用被 warning 抓到），
   且 64KB 管道满会与 `try_wait` 互等死锁。改为 stdin/stdout/stderr 各起线程 + 主线程轮询。
6. **`gates` 里那条记录少了 `external_resource_review`**：原实现靠「同一 dict 对象」共享，
   Rust 里需要最后统一 push。
7. **`k_meta` 自动同步把人工判断升级掉了**：overlay 说 `K0/Candidate`（「只有目标侧描述、
   没有原始请求响应」），按 `verified_note` 猜的回填写成 `K3/Field-validated`。修法是加
   `FROZEN_BASIS`：人工审阅行冻结，自动同步跳过；并把 overlay 的 49 条判断**迁进 `k_meta`**
   后从 overlay 退休（见 5.2）。

## 5. 两处需要单独说明的决定

### 5.1 不用 clap / tempfile / anyhow

`vendor/` 里没有这三个 crate，而离线构建是硬要求。手写参数解析（`Args::parse` + `invalid_choice`
按 argparse 文案拼）约 60 行、临时文件用 `util::temp_path` 约 10 行；引入三个新依赖要连带
vendor 一堆传递依赖，代价大于收益。**这不是「拒绝成熟库」**：参数解析与临时文件在本仓库
属于平台内部协议面（要逐字复刻 argparse 的报错文案给运维脚本用），自研边界清楚，理由记在
`Args::parse` 的文档注释里。

### 5.2 overlay 从「并行投影」退休成「迁移源」

`validate_overlay` 的规则是「库里已有权威 `k_meta` 就该删 overlay 行」。2026-12-02 的 P0-1
回填之后 49 条全部命中这条规则，于是校验恒 `FAIL`。直接删 overlay 会丢掉人工给的证据边界，
所以新增 `rtis-curate apply-overlay [--apply]`：

1. overlay 的字段（`archetypes`/`technology_tags`/`method_tags`/`evidence_level`/`lifecycle`/
   `dedup_key`/…）覆盖写入 `k_meta`；
2. 这些行 `verification_basis` 置 `curated_overlay` 冻结，自动同步不再碰；
3. 把这些条目从 overlay 移除（保留 `_retired_note` 记录迁移时点与条数）。

结果：`validate-overlay` → `PASS: 0 curation entries; 2 external entities; 25 resolved relations`。
同时修了一个连带缺陷：关系端点解析原先只认 overlay 条目，条目退休后所有指向这些卡片的
关系会变成 `unresolved source`；改为同时认 `k_meta JOIN poc` 的 code。

## 6. 回归结果（全部真跑）

```
cargo test --offline -p rtis-kit --lib        → 60 passed
cargo test --offline -p rtis-search --lib     → 60 passed
cargo test --offline -p context-broker --test rtis_source → 6 passed（含真 kit）
cargo test --offline -p tool-engine --test first_batch_b5 → 2 passed（含端到端派发）
cargo test --offline -p tool-engine --test first_batch_b2 → 2 passed
cargo clippy --offline -p rtis-kit -p rtis-search -p context-broker -p tool-engine -p agent-engine --all-targets → 0 warning
cargo test --offline --workspace --no-fail-fast → 仅 1 个目标红（见 6.1）
bench_v2（真库）→ recall 11/11, mrr 0.818, 负样本 0/3
rtis-curate validate-overlay → PASS（rc=0）
MCP 冒烟：initialize 回 rt-knowledge 2.0.0；tools/list 11 个；redteam_poc_search 走 rtis-search 引擎返回 ok
任务编排冒烟（隔离 RTIS_ROOT）：task new → gate（5 命中）→ outstanding → route → profile set 全部 ok
```

### 6.1 唯一红：`first_batch_b3b4`（既有失败，非本批引入）

`b4_five_rtk_manifests_pass_nine_checks_and_register` 报 `NotFound`，因为
`manifests/tools/rip.evidence.rtk.{auth,ledger,lint,mcp,scaffold}.{json,yaml}` 在
2026-12-02 11:53（本会话开始前）已被另一批工作删除，`git status` 里是 10 个 `D`。
不恢复——恢复会让 5 个已下线工具重新出现在 `tools/list`。应由那批工作同步更新 fixture。

并行跑时的额外红（固定文件名 `dev-*.db` 被同 crate 多个测试文件互踩）是既有测试隔离问题，
串行即消失，见 2026-12-02 报告 §11.4。

## 7. 回滚

```bash
git checkout -- integrations/rtis/rt.py integrations/rtis/rtis.py \
  integrations/rtis/eri_adapter.py integrations/rtis/shadow_compare.py \
  integrations/rtis/curation integrations/rtis/tests
git checkout -- integrations/rtis/rtis_mcp.mjs scripts/rtis_kb_worker.py scripts/rip_cli_worker.py
git checkout -- manifests/tools/rip.kb.rtis.json manifests/tools/rip.kb.rtis.yaml \
  manifests/tools/rip.kb.eri.json manifests/tools/rip.kb.eri.yaml
# crates/rtis-kit 保留即可（不被调用方引用时是死代码，不影响构建）
```

数据库回滚不需要：本批对 `knowledge.db` 只有 §5.2 的 overlay 迁移（可逆——overlay 原文与
迁移前 DB 副本都留了，见 §8）。

## 8. 备份

```
/tmp/kb-before-overlay-<ts>.db            apply-overlay 前的 knowledge.db
/tmp/overlay-before-<ts>.json             apply-overlay 前的 k_meta_overlay.json
integrations/rtis/knowledge.db.bak-1796218524       七缺陷批前（28MB）
integrations/rtis/knowledge.db.bak-p27-1796224045    P2-7 前（34MB）
rip-data/caller-registry.db.bak-p13-1796220229       P1-3 前
/tmp/py-backup/rtis-py-<ts>.tar.gz                   13 个 .py 原件（会话临时）
```

## 9. 已知取舍

1. **`rtis-bridge.js` 仍在**：它承载 node 侧的 `k_meta` 投影与 `k_event` 遥测，`rtis_kb.mjs`
   （命令面）与 `rtis_mcp.mjs`（MCP 面）都依赖它。检索引擎本身已换成 `rtis-search`，
   bridge 里手写的那套分词与打分是 2026-12-02 批的成果，本批没有继续外移——理由是它已经
   稳定且被 3 个入口共用，动它的收益低于回归风险。若要彻底退掉 node，需要把 `k_event`
   写入与 `k_meta` 投影也搬到 Rust，属于下一批。
2. **`scripts/` 的两个 worker 仍是 Python**：它们是平台 Worker Protocol 的实现
   （`worker_runtime` 基类、健康检查、取消协议），不在 `integrations/rtis` 范围内。本批只让
   它们学会 spawn Rust 二进制。
3. **`manifests/tools/rip.kb.eri` 的 `runtime.type` 仍是 `python_worker`**：跑的是 worker，
   被调的 `rtis-eri` 是 Rust。语义没问题，形状没变，改它要动 manifest schema 与派发面。
4. **可执行文件不在 git 里**：`target/` 不入库，部署时要 `cargo build -p rtis-kit --bins`
   或把二进制拷到 kit 目录命名 `rt`/`rtis-task`/`rtis-eri`/`rtis-shadow`/`rtis-curate`。
   `selftest_wsw7.sh` 的守卫已按 `target/debug/rt` 存在与否分面 SKIP。

## 10. 下一批建议

1. 把 `rtis-bridge.js` 的 `k_meta` 投影与 `k_event` 遥测搬进 `rtis-search`，让 node 面只剩
   `rtis_kb.mjs`/`rtis_mcp.mjs` 两个薄壳（或直接用 `rt mcp` 取代它们）。
2. `crates/plugin-runtime/src/ingest.rs` 里对 RTIS 的注释仍提到 `rtis.py`，读代码的人会被误导。
3. `first_batch_b3b4` 的 fixture 清单需要由删除 RTK manifest 的那批工作同步，否则那里会一直红。
