# F5-a3 · 双跑一致性判据与对比命令

> 本稿为 REQ-2026-001-05（F5）的 a3 交付物。
> 用途：双跑期（`RIP_DUAL_RUN=on`）内，判定「旧路径」与「新路径」输出是否一致，作为切换（S1~S5 完成）的硬门槛之一。
> 判据覆盖 a2 迁移五步 S1~S5 的每一处语义变更。

---

## 1. 判据总纲

**一致性 = 对同一输入集合，新旧路径的「对外可观察输出」逐字节一致**。分两类：

| 类型 | 适用耦合 | 对比对象 |
|---|---|---|
| 索引一致（读路径） | C-3（直读 schema → 中性索引）、C-5 读侧 | 旧 `load_rtis_*` SQL 结果 vs 新「中性索引导出」结果 |
| 检索一致（子进程） | C-1（RtisSource）、C-2（PocReference）、C-4 装配 | 旧 `rt.py`/`rt` 子进程输出 vs 新「统一载体 + 环境变量」输出 |

---

## 2. 对比命令（可直接粘贴）

### 2.1 C-3 / C-5 读侧：索引一致性

旧路径（直读 domain 私有表）：
```bash
# 旧：search-engine 直读 knowledge.db 的 poc/k_meta 表
cargo run --offline -p rp-search-index -- --rtis-db integrations/rtis/knowledge.db \
  --curation-overlay integrations/rtis/curation/k_meta_overlay.json \
  --dump-index /tmp/old-index.jsonl
```

新路径（读 domain 导出的中性索引）：
```bash
# 新：domain 先导出中性索引，core 读它
RIP_DOMAIN_EXPORT=/tmp/domain-export.jsonl \
cargo run --offline -p rp-search-index -- --dump-index /tmp/new-index.jsonl
```

判据命令：
```bash
# 排序后逐字节比对（排序键=记录的自然主键，避免行序噪声）
sort /tmp/old-index.jsonl > /tmp/old.sorted
sort /tmp/new-index.jsonl > /tmp/new.sorted
diff -u /tmp/old.sorted /tmp/new.sorted && echo "C-3/C-5 读侧一致" || echo "不一致，见 diff"
```

### 2.2 C-1 / C-2 / C-4：检索一致性

旧路径（`rt.py` Python 载体）：
```bash
# 旧：verification-engine 的 provider 调 rt.py
python3 integrations/rtis/rt.py poc search --q "weblogic" --limit 5 > /tmp/old-retrieval.txt
```

新路径（`rt` Rust 载体 + 环境变量）：
```bash
# 新：统一 Rust 载体
RIP_RTIS_DIR=integrations/rtis integrations/rtis/rt poc search --q "weblogic" --limit 5 > /tmp/new-retrieval.txt
```

判据命令：
```bash
diff -u /tmp/old-retrieval.txt /tmp/new-retrieval.txt && echo "检索一致" || echo "不一致，见 diff"
```

---

## 3. 输入集合（固定夹具，保证可复现）

双跑对比必须用**同一份固定夹具**，不能用「各跑各的实时库」：

| 夹具 | 路径 | 用途 |
|---|---|---|
| 查询词集 | `docs/architecture-3.0/audit-f5/fixtures/queries.txt` | 检索一致性的输入（每行一个查询词，覆盖组件名/中文/漏洞号/正文特征四类） |
| 索引夹具 | 用 `integrations/rtis/knowledge.db` 的只读副本（`/tmp/knowledge-fixture.db`） | C-3 索引导出对比 |

> 夹具不落生产库；副本由 `cp` 生成，只读使用，不写回。

---

## 4. 差异判据（什么算「可接受差异」）

`diff` 有输出不代表失败，按下面分类：

| 差异类型 | 判定 | 处理 |
|---|---|---|
| 行序差异 | 可接受 | 已用 `sort` 消除，不应再出现 |
| 时间戳/随机盐 | 可接受 | 对比前用 `sed` 归一化时间戳/随机字段 |
| 字段名/结构差异（新路径多/少字段） | **需评审** | 逐条登记理由，架构负责人裁决是否接受 |
| 值差异（同一字段内容不同） | **不一致** | 阻断切换，回退该步，定位根因 |

**接受项登记格式**（写入 `03-dual-run-consistency.md` 的「已接受差异清单」节）：
```
- [日期] [耦合] [字段] [旧值→新值] [理由] [裁决人]
```

---

## 5. 一致性达标线

- **硬达标**：`diff` 输出为空（行序/时间戳已归一化后）。
- **评审达标**：存在「已接受差异」且逐条登记 + 架构负责人裁决通过。
- **不达标**：存在未登记的「值差异」。

切换门槛（承接 a2 §5）：a3 只有「硬达标」或「评审达标」才算通过；「不达标」阻断切换。

---

## 6. 给下一棒

- 本稿是**判据与命令**，不实际跑双跑（双跑在 dev 列实现 S1~S5 后才有「新路径」可跑）。
- 夹具 `queries.txt` 由 dev 棒在实现时按 §3 补全（四类查询词各 ≥5 条）。
- 对比命令已可粘贴，dev 棒实现每步后直接跑对应命令，结果贴进卡片评论。
