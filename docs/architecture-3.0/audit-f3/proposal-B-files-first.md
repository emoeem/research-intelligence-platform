# F3 · L2 Capability Plane 统一注册机制 —— 并列稿 B（文件优先 / files-first）

- 需求：REQ-2026-001 / 功能点 p3（F3） · 卡片 t-076c1b5d
- 作者：架构师 · 2026-12-04
- 定位：**并列稿 B**，与定稿稿 A（`proposal-A-registry-plane.md`）二选一
- 一句话：把 `manifests/registry/` 做成唯一事实源，DB 只做**读缓存 + 审计追加**，注册动作 = 提交一个 JSON 文件到仓库。

---

## 1. 与稿 A 的差别（一表看清）

| 维度 | 稿 A（DB 注册面） | 稿 B（文件优先） |
|---|---|---|
| 事实源 | `registry_entry` 表 | `manifests/registry/<kind>/<entry_key>.json` |
| 新增一项 | 写 manifest + `rp-registry register`（写库） | 写 manifest + `git commit` |
| 评审方式 | 看板卡 + 契约测试 | **PR diff**（天然可评审） |
| 版本升级 | DB UPSERT + superseded 切换 | 同目录加文件 + 改 `current` 指针 |
| 灰度 | `registry_entry_rollout` 流水表，改一个数字立即生效 | 改 JSON 里的 `rollout_percent` → 要 commit + 部署 |
| 审计 | `audit_event`（同事务） | git log + `audit_event`（只在 `rp-registry sync` 时补写） |
| 迁移 | 需要 035（4 张表） | **零迁移** |
| 回滚 | DROP 四张表 | `git revert` |
| 运行时读取 | SQLite 查询 | 启动时全量加载进内存（189 项 × ~2KB ≈ 380KB） |
| 多实例 | SQLite 单库 | 天然一致（同一份 git 树） |

---

## 2. 目录结构

```
manifests/registry/
├── tool/                 rip.doc.parse.json  …            （51 项，从 manifests/tools/ 派生，不复制业务字段）
├── plugin/               knowledge.mitre-attack.json      （17 项，从 manifests/plugins/catalog.json 派生）
├── skill/                active-scan.json  …               （125 项）
├── workflow/             WF-03.json  …                     （13 项）
├── mcp_gateway/          rip.mcp.default.json              （1 项，新建）
├── connector/            http.api.v1.json                  （新建）
├── parser/               parse.markdown.json  …            （4 项，与 parsing_worker 的 CAPABILITIES 对齐）
├── model_provider/       openai.compatible.json            （1 项，a3 样例）
├── evaluator/            evaluate.knowledge.json           （3 项）
└── index.json            ← 派生索引（生成物，CI 校验不得手改）
```

**`index.json` 由 `rp-registry build-index` 生成**，内容 = 全部注册项的 `{kind, entry_key, version, lifecycle, rollout_stage, rollout_percent, content_hash}`。CI 校验：跑一遍生成，与提交的 `index.json` 逐字节比对，不一致即红 —— **这就是稿 B 的「假绿防护」**：人可以改散文件但改不动索引，或者改了索引但散文件不一致，两种漂移都会被 CI 抓。

---

## 3. 注册项文件形状

`tool` / `plugin` / `skill` / `workflow` 四类**只存注册元数据 + 指针**（`authority='external'` 语义），业务字段不复制：

```json
{
  "schema_version": "1",
  "kind": "tool",
  "entry_key": "rip.doc.parse",
  "version": "0.1.0",
  "contract_version": "1.0.0",
  "authority": "external",
  "lifecycle": "ENABLED",
  "governance": "ACTIVE",
  "trust_level": "official",
  "permission_level": "T0",
  "owner_crate": "tool-registry",
  "contract_ref": "manifests/tools/rip.doc.parse.yaml",
  "content_hash": "3e5dea301358ffdd1bad2727c10a39656b209020fbfbb2b680b5473577c22c87",
  "rollout_stage": "on",
  "rollout_percent": 100,
  "source_system": "tool-registry"
}
```

`mcp_gateway` / `connector` / `parser` / `model_provider` / `evaluator` 五类（无原表）额外带 `ext` 块，白名单同稿 A §8.1：

```json
{
  "...": "同上公共字段，authority='registry_entry'",
  "ext": {
    "api_style": "openai-compatible",
    "models": ["deepseek-chat", "moonshot-v1-8k"],
    "max_output_tokens": 8192
  }
}
```

---

## 4. 契约与校验

复用稿 A 的 `schemas/registry-entry/v1.json`（**两稿共用同一份契约**，这是刻意的：契约不因承载方式而变，正好证明「接口与实现分离」）。

`rp-registry` 的子命令在稿 B 下变成：

| 命令 | 稿 B 语义 |
|---|---|
| `validate --file F` | 单文件 schema + 语义校验 |
| `build-index` | 扫 `manifests/registry/` 生成 `index.json` |
| `verify` | 校验 `index.json` 与散文件一致 + 内容哈希可复算 |
| `list` / `get` | 读 `index.json`（**不读 DB**） |
| `sync --db` | 把 `index.json` 灌进 DB（只写 `registry_entry` + `audit_event`，作为审计副本） |
| `audit --since` | 读 `audit_event`（由 `sync` 写入）或 `git log --format` |

---

## 5. 稿 B 的真实优势（为什么不直接否决它）

1. **零迁移**。035 不用写，`database::migrate` 不碰，回滚风险为零。
2. **PR 即评审**。`manifests/tools/` 的 51 个文件已经是这个模式，团队已经习惯。新能力接入 = 一个 PR，diff 就是全部变更。
3. **天然多实例一致**。稿 A 在多实例部署下每台机器的 SQLite 要各自 register，稿 B 只要 git pull。
4. **回滚最干净**。`git revert` 一次提交，连审计都留在 git 里。

---

## 6. 稿 B 被否决的三条硬理由（这是它落选的原因）

### 6.1 a4 的「按时间列出变更」在纯文件下不可判定

a4 原文：「注册项的变更（新增、升级、下线）产生可审计记录，查询命令能按时间列出」。

稿 B 下「时间」只能取两个来源，**两个都不满足**：

- **git log**：`git log --format=%ai` 给的是**提交时间**，不是生效时间；`author` 是提交人，不等于批准人；而 `rp-registry audit --actor 架构师` 无法工作，因为 git author 是邮箱。更致命的是：**未提交的本地改动没有任何记录**（`manifests/registry/*.json` 改了但没 commit，`list` 会读到新值，`audit` 什么都没有）—— 审计与事实脱节。
- **`audit_event` 由 `sync` 补写**：那就是「先把事实改成新的，再补写一条记录说它变了」。中间窗口里审计是错的。且 `sync` 忘了跑就永久缺失。

稿 A 用「同事务 emit」把这两件事绑死：要么改成功且留痕，要么不改。**这是 a4 唯一可判定的实现。**

### 6.2 灰度在文件下需要「commit + 重部署」才能改一个数字

`rollout_percent` 的业务含义是「现在把 5% 放出去，观察 30 分钟，没问题再调到 20%」。稿 B 下每次调数字都要：改文件 → commit → push → CI → 部署 → 重启加载。**这不是灰度，这是发布。**

稿 A 的 `rp-registry rollout --entry X --percent 20` 是一条 `INSERT INTO registry_entry_rollout`，立即生效、留下流水、可回滚。

### 6.3 189 项全量加载进内存的时机问题

稿 B 的 `list`/`get` 读 `index.json` 需要每次读盘或启动加载。`rp-tool`/`rp-plugin` 是**短命 CLI 进程**（每次调用都启动），每次都要解析 ~380KB JSON —— 与稿 A 的一条索引查询（<50ms 预算）相比是数量级差距。这不是性能上不可接受，而是**给所有既有 CLI 加了一个新的启动依赖**（`manifests/registry/index.json` 必须存在且新鲜，否则 CLI 报错）—— 引入了一个新的失败模式。

---

## 7. 稿 B 保留下来的东西（写进稿 A）

稿 B 的核心洞察 —— **清单层是新增能力的唯一提交点，DB 是从清单派生的** —— 被稿 A 完整吸收：

- `manifests/model-providers/`、`manifests/connectors/` 等新目录照建（a3 样例就落在这里）
- `manifests/registry/index.json` 的「生成物 + CI 校验配置一致」思路，转成 `rp-registry reconcile`（§A.5.3）
- `authority='external'` 不复制业务字段，就是稿 B「指针而非搬运」的保留

**所以两稿的真正分歧只有一处**：可变状态（lifecycle / rollout）住在 git 还是住在 DB。稿 A 选 DB，因为 a4 的时间语义与灰度语义都要求「立即生效 + 立即留痕」。

---

## 8. 如果产品否决稿 A、选稿 B，需要追加什么

1. 在 PRD 里把 a4 的验收改写成「变更可从 `git log` 追溯 + 提交时校验 author/committer 与批准人一致」——**这是需求变更，不是实现细节**。
2. 灰度语义降级为「发布级灰度」（改一次数 = 一次发布），并明确 `rollout_percent` 的生效时机是部署后。
3. `manifests/registry/index.json` 进 CI 强校验，否则稿 B 的整套一致性假设崩塌。

**这三条都必须产品签字，架构侧不能自行降级。**
