# F1-a2 · Rust Core 与 Python Workers 职责划分

Date: 2026-12-04
Git HEAD: `2ab9003c335c676cb95f0f4b68ba2e75c99cfa8c`

判定依据：`manifests/tools/` 全量（JSON 50 + YAML 22，按 id 去重后 **51 个唯一 id**）的 `runtime.type` 字段 + 各 worker 文件的 `NAME` 常量 + `crates/*/Cargo.toml`。

**51 个唯一 id 的 `runtime.type` 实测分布：`native_rust` 29 · `python_worker` 20 · `podman_host` 2。**
（若只扫 `*.json` 会得到 29/19/2=50 —— 漏掉只以 YAML 存在的 `rip.http.tls_inspect`。这个坑本次已踩过并修正。）

## 1. 总原则（从代码里读出来的，不是设计愿景）

| 侧 | 承载什么 | 边界依据 |
|---|---|---|
| Rust Core | 状态机、事务、持久化、契约校验、HTTP 表面、编排 | 需要 ACID / 需要跨进程一致 / 需要类型约束的东西 |
| Python Worker | 单个纯计算或单次外部进程调用（解析、向量化、审计、解码） | 无状态、可重放、输入输出皆是 JSON 的东西 |
| native_rust（外部二进制） | 宿主机已装成熟工具的薄适配 | 见仓库 AGENTS.md「Host Software First」 |
| podman_host | 不可信代码 / 重型运行时 | 目前只有 2 个：nuclei、zap |

**这条边界的实证**：`rip.text.embed` 的 manifest 声明 `runtime.type=python_worker`，而它的输出契约要求 `dim` 必须等于后端维度、冲突时返回 `-32602`——即"计算在 Python，契约校验在 Rust"。这是全仓最清晰的示范样本。

## 2. 同一职责在两侧的分布（重叠清单）

### 2.1 完全重叠（同一能力两套独立实现）

| 能力 | Rust 侧 | Python/其它侧 | 重叠性质 | 编号 |
|---|---|---|---|---|
| RTIS 知识检索 | `crates/rtis-search/`（3,356 行，含 tokenize/ranking/synonyms/governance）+ `crates/rtis-kit/`（10,005 行）+ `target/debug/rt` CLI | `scripts/rtis_kb_worker.py`（4,953 B，worker_name=`rtis-kb-worker`）+ `integrations/rtis/rtis_kb.mjs`（Node 引擎） | **四套实现**（Rust CLI / Rust crate / Python worker / Node mjs） | a4 V-06 |
| 关键词检索 | `crates/search-engine/`（4,211 行，BM25/vector） | `scripts/rip_kb_search.py`（3,024 B，经 `rip-cli-worker`） | 两套，检索口径可能不一致 | a4 V-09 |
| 统一检索 | `crates/unified-search/`（1,062 行，RRF/MMR） | `scripts/rip_unified_search.py`（经 `rip-cli-worker` 的 `rip.kb.unified_search`） | 两套 | a4 V-09 |
| 知识盘点 | `crates/rtis-search/src/kmeta.rs` | `scripts/rip_inventory.py`（`rip.kb.inventory`） | 两套 | a4 V-09 |
| ETL 状态 | `migrations/*` 有 `etl_run_log` 表 | `scripts/rip_etl_status.py`（`rip.ops.etl_status`） | 报表在 Python，表在 SQLite | — |

### 2.2 职责正确分离（可作 F2 的正面样本）

| 能力 | Rust 负责 | Python 负责 | 交界 |
|---|---|---|---|
| 文档解析 | `document-router` 派发 + IR 校验（`tool_registry::jsonschema_lite`） | `parsing_worker.py`（`parsing-worker`） | Rust 定 schema，Python 出 JSON |
| 向量化 | 契约校验（dim 协商、错误码） | `embedding_worker.py`（`embedding-worker`） | 同上 |
| 目录抽取 | 入库事务 | `catalog_worker.py`（`catalog-extract-worker`） | 同上 |
| 评分 | 阈值与门禁（`research-engine::capabilities::evaluator.rs:225`） | `evaluation_worker.py`（`evaluation-worker`） | Rust 判过线，Python 算分 |
| STIX | 存储与关系（`intel-db/src/knowledge_graph.rs`） | `stix_decoder_worker.py`、`stix_interop_worker.py` | Rust 存，Python 转 |

### 2.3 共享 shim（粒度问题，不是职责问题）

`scripts/rip_cli_worker.py`（`rip-cli-worker`）被 **10 个工具**复用：

| 工具 id | 实际脚本 |
|---|---|
| `rip.evidence.rtk.auth` | `scripts/` 下 rtk auth |
| `rip.evidence.rtk.ledger` | rtk ledger |
| `rip.evidence.rtk.lint` | rtk lint |
| `rip.evidence.rtk.mcp` | rtk mcp |
| `rip.evidence.rtk.scaffold` | rtk scaffold |
| `rip.kb.eri` | `eri_adapter.py` |
| `rip.kb.inventory` | `rip_inventory.py` |
| `rip.kb.keyword_search` | `rip_kb_search.py` |
| `rip.kb.unified_search` | `rip_unified_search.py` |
| `rip.ops.etl_status` | `rip_etl_status.py` |

**判定：这是"一个 worker 进程 pool"而非"一个能力实体"。** manifest 的 `worker_name` 语义因此被稀释——`worker_name` 本应是"能力归属"，现在变成了"执行载体"。F2 定 L2 注册契约时要把这两个字段拆开：
- `runtime.worker_name` = 执行载体（pool 名，可共享）
- `capability.id` = 能力归属（唯一，不可共享）

当前 manifest schema 只有前者，没有后者——**这是 F2 必须新增的字段**。

## 3. 调用入口矩阵（照这个查"某个能力从哪进"）

### 3.1 Rust → Python 的入口

唯一路径：`tool-engine` → `runtime-gateway` → `python_worker` 适配器 → `python3 -I workers/python/<x>_worker.py`

manifest 里写死的 command 形态（以 `rip.text.embed` 为例）：
```json
"command": ["python3", "-I", "workers/python/embedding_worker.py"],
"working_dir": "repo://research-platform",
"restart": "pooled",
"venv": { "path": "workers/python/.venv", "direct_deps": ["numpy","onnxruntime","tokenizers"] }
```

### 3.2 Python worker 实体 → capability 的映射（实测全表）

| capability（manifest id） | worker_name | 实体文件 | 侧 |
|---|---|---|---|
| `rip.doc.parse` | `parsing-worker` | `parsing_worker.py:335` | py |
| `rip.kb.evaluate` | `evaluation-worker` | `evaluation_worker.py:169` | py |
| `rip.kb.rtis` | `rtis-kb-worker` | `scripts/rtis_kb_worker.py` | py（与 Rust 重叠） |
| `rip.knowledge.catalog.extract` | `catalog-extract-worker` | `catalog_worker.py:179` | py |
| `rip.knowledge.stix.decode` | `stix-decoder-worker` | `stix_decoder_worker.py:60` | py |
| `rip.knowledge.stix.interop` | `stix-interop-worker` | `stix_interop_worker.py:116` | py |
| `rip.ops.worker-runtime` | `abstract-worker` | `workers/python/runtime/worker_runtime.py:155` | py |
| `rip.security.extension.audit` | `extension-audit-worker` | `extension_audit_worker.py:323` | py |
| `rip.text.embed` | `embedding-worker` | `embedding_worker.py:247` | py |
| （上述 10 个 `rip-cli-worker`） | `rip-cli-worker` | `scripts/rip_cli_worker.py` | py |
| `rip.http.tls_inspect` | `tls_inspect-worker` | `tls_inspect_worker.py:31` | py（manifest 为 `rip.http.tls_inspect.yaml`，**只有 YAML 版**）|

### 3.3 Rust 侧入口（native_rust）

29 个 `native_rust` 工具（按唯一 tool id 计）的 `runtime.binary` 落点实测分布：

| 落点 | manifest 数 | 唯一 binary 数 | 明细 |
|---|---|---|---|
| 宿主机 `/usr/bin/*` | **21** | 20 | 7z（`rip.archive.extract` 与 `rip.archive.list` 共用一份 binary）、hashcat、magick、tesseract、soffice、pdfinfo、pdftotext、ffmpeg、ffprobe、nmap、masscan、naabu、nuclei、dnsx、katana、subfinder 等 |
| 仓库内 `target/{debug,release}/` | **3** | 3 | `rp-knowledge-fetch`、`rp-plugin`、`rip-semgrep-guard` |
| `tools/host-wrappers/*.sh` | **4** | 4 | `dirsearch.sh`、`nikto.sh`、`sqlmap.sh`、`zap-baseline.sh` |
| 仓库外绝对路径 `/home/emo/rt3-target/release/` | **1** | 1 | `rp-wsw-browser` |
| **合计** | **29** | **28** | 唯一 binary 比 manifest 少 1，因为 `7z` 一份 binary 被 `rip.archive.extract` 与 `rip.archive.list` 两个 capability 共用 |

复算命令：`grep -h '"binary"\|^  binary:' manifests/tools/*.json manifests/tools/*.yaml | sed 's/.*: *"\?//;s/"\?$//' | sort | uniq -c`

**原稿的两处错误已修正**：①原写「11 个指向 `/usr/bin/*`」，实测是 **21 个 manifest**（原数漏了半数以上）；②原清单里的 **`frida` 在任何 manifest 里都不是 binary**，它只出现在 `tool` 表的历史脏行里（见 a4 V-10 与 F2 的 20 行脏数据迁移项），**不得作为 binary 落点证据引用**。

**问题（a4 V-10）：`manifests/tools/` 里存在绝对路径污染**，例如：
- `rip.knowledge.document.fetch` → `/media/emo/code/pensting/research-platform/target/release/rp-knowledge-fetch`
- `rip.wsw.browser` → `/home/emo/rt3-target/release/rp-wsw-browser`（**指向仓库外**）
- `rip.security.semgrep.python` → `/media/emo/code/pensting/research-platform/target/debug/rip-semgrep-guard`

这些 manifest 换机器即失效，且 `rip.wsw.browser` 直指 `/home/emo/` 下的另一个 checkout。F3 必须改成 `repo://` 解析或 `PATH` 查找。

## 4. 交接结论（给 F2 的输入）

1. L2 注册契约必须把 `runtime.worker_name`（执行载体）与 `capability.id`（能力归属）拆成两个字段，否则共享 shim 会持续污染能力图。
2. RTIS 检索是最大重叠源，四套实现必须在 F2 里裁决保留几套、其余如何降级为适配层。
3. **修正前一条自查结论**：`tls_inspect_worker.py` **不是孤儿**。它的 manifest 是 `manifests/tools/rip.http.tls_inspect.yaml`（22 个 YAML 里唯一不与 JSON 重复的那个 id）。原判断错误的原因：只 grep 了 `*.json`。**这条已修正，F2 不要按「孤儿 worker」处理。**
4. manifest 绝对路径污染是**跨机器不可用**级别的缺陷，优先级应高于任何重构。
