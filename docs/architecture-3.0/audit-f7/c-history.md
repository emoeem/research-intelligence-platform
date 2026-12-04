# c-history · 检索历史与可复用结论

> F7「不倒退判据与回归」方案棒的检索历史留痕。

## 一、已核实的既有事实

1. **历史「三道门禁」口径**：docs/SESSION-HANDOFF.md 记录 Phase 2~10 每阶段收口都跑「cargo test --offline --workspace 全绿 + clippy -D warnings 零告警 + worker unittest 全绿」，Phase 5 起加 web 五门禁。本期 F6 的三条硬门禁（契约 / 依赖方向 / 单模块独立构建）是架构 3.0 **新增**的并列门禁，与既有门禁不冲突。
2. **迁移执行器**：`crates/database/src/migrate.rs` 按 `NNN_name.sql` 版本号升序执行，`PRAGMA user_version` 幂等，执行后补写 user_version；`guard_alter_add_columns` 对 ALTER ADD COLUMN 做幂等守卫。035/036 是纯新增表 + 触发器，走该执行器安全。
3. **schema_version 双写**：`migrations/001_init.sql:38-44` 建 `schema_version` 表 + `PRAGMA user_version` 双写；主库 `platform.db` 当前 user_version=34、schema_version 最大 34，与 34 个迁移文件一致。
4. **审计表结构**：`audit_event` 在 `001_init.sql` 定义，含 event_id/ts/actor/action/entity_type/entity_id/correlation_id/detail/permission_level/source_system/source_pk/created_at/updated_at/schema_version/trace_id 14 列；036 的触发器按此列 INSERT。

## 二、已排除的误判

1. **「035/036 在主仓」** → 已排除：主仓 migrations/ 到 034，035/036 只在 F3 worktree（`.agents/worktrees/REQ-2026-001-03-076c1b5d/migrations/`）。故 a3 验证必须用 F3 worktree 的迁移文件 + 主仓副本库。
2. **「迁移会 ALTER 既有表 / 迁移数据」** → 已排除：逐字读 035/036 源码，全部是 CREATE TABLE / CREATE TRIGGER，零 ALTER、零 DML（除触发器的审计 INSERT）。
3. **「1 个失败测试是本期引入」** → 已排除：交叉判据（断言注释预写但未更新 + 本期 worktree 不含新增 manifest + 未触碰该测试逻辑）证明是 pre-existing 断言漂移。

## 三、可复用结论

1. **回归取证顺序**：三侧命令与 CI job 一一对应（cargo test / unittest discover / vitest），先跑全量再精确统计 `test result:` 行（正则须同时匹配 `ok.` 与 `FAILED.` 两形态），退出码用重定向到文件避免 `grep`/`tail` 吞码。
2. **迁移回滚验证模板**：副本库（`cp` 而非原地）→ 应用迁移 → 验证新对象 + 触发器功能（INSERT 触发审计计数）→ DROP 回滚 → 断言新对象归零 + 既有表保留。此模板可直接复用于后续任何迁移交付的 a3 验证。
3. **pre-existing 测试漂移的定性判据**：断言注释与断言值不一致 + 失败项不在本期 worktree 改动集 + 测试遍历的是磁盘全量而非 git tracked 清单，三者齐备即可定性为 pre-existing，登记留独立缺陷卡而非在本卡修。
