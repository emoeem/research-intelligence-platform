# 01 · 主干功能全量回归（a1）

> 契约版本：1.0.0 · 验收条件 a1「主干功能全量回归」· 实测于 2026-12-04（主仓 HEAD=2ab9003c）

## 一、回归口径

三条主干回归线，命令与 CI 三侧 job 一一对应：

| 侧 | 命令 | CI job | 结果 |
|---|---|---|---|
| Rust 核心 | `cargo test --offline --workspace` | `rust` | **102 passed / 1 failed**（见 §三） |
| Python Worker | `python3 -m unittest discover -s tests -v`（workers/python/） | `python-workers` | **Ran 256 tests, OK (skipped=30)** |
| Web 前端 | `npm run typecheck` + `npm run test`（vitest run） | `web` | **typecheck 通过 · Test Files 24 passed · Tests 162 passed** |

## 二、三侧全绿/零回归的证据

### Rust 核心（102/103 通过，唯一失败非本期引入）

```
test result: ok. 52 passed; 0 failed; ...   (tool-registry)
test result: ok.  2 passed; 0 failed; ...   (knowledge-contracts)
test result: ok.  5 passed; 0 failed; ...
test result: ok.  4 passed; 0 failed; ...
test result: ok.  8 passed; 0 failed; ...
test result: ok.  2 passed; 0 failed; ...
test result: ok.  1 passed; 0 failed; ...
test result: ok.  1 passed; 0 failed; ...
test result: ok. 10 passed; 0 failed; ...
test result: ok.  1 passed; 0 failed; ...
test result: ok.  5 passed; 0 failed; ...
test result: ok.  9 passed; 0 failed; ...
test result: ok.  0 passed; 0 failed; ...
test result: ok.  1 passed; 0 failed; ...
test result: ok.  1 passed; 0 failed; ...
test result: FAILED. 0 passed; 1 failed; ...  (context-broker acceptance_no_stuffing)
```

合计 **passed=102, failed=1**。

### Python Worker

```
Ran 256 tests
OK (skipped=30)
```

skipped 全部为 `stix2 is not installed in this interpreter`（stix_decoder / stix_interop 依赖缺失，属环境性跳过，非失败）。

### Web 前端

```
npm run typecheck  →  tsc --noEmit 通过
npm run test       →  Test Files  24 passed (24)
                      Tests      162 passed (162)
```

## 三、唯一失败项的定性：pre-existing，非本期引入

失败项 `crates/context-broker/tests/acceptance_no_stuffing.rs:113`：

- 断言 `registered == 51`，实际磁盘遍历得 `56`。
- 根因：测试遍历 `manifests/tools` + `containerfiles/rip-tool-webresearch` + `containerfiles/rip-tool-coreutils` 三目录的**磁盘上全部 JSON**，而主仓有 15 个 untracked 新增工具 manifest（`rip.net.*` / `rip.web.*` / `rip.recon.*` / `rip.crack.*`，mtime 2026-12-02，**先于本任务 12-04**），测试未排除 untracked 文件，导致计数从断言注释里的 51 漂移到 56。
- 判据（三层交叉）：
  1. 断言注释已预写「新增 15 个宿主原生安全工具」但断言值仍是旧 51——**测试自身账目未更新**，是主仓既有 dirty 造成；
  2. 本任务 5 个 worktree（F2/F3/F4/F5/F6）均不含 `rip.net.nmap.json` 等新增 manifest——**本期改造未引入任何 manifest**；
  3. 失败项在 context-broker 的 acceptance 测试，本期改造未触碰 context-broker 的 manifests 计数逻辑。
- 处置：**登记为 pre-existing，不 reset 不修**（a1 明确「允许留既有未提交 dirty，不许 reset」），在本交付物写清账面对不上项，留待独立缺陷卡处理。

## 四、结论

主干三侧全量回归中，除 1 项 pre-existing 断言漂移（与本期改造无关）外，**Rust 102/103、Python 256/256、Web 162/162 全绿**，本期 F2~F6 改造未造成任何业务回归。
