//! P1-7c 验收（ROADMAP §2.3 P1-7c 判据原句，TOOL-CONTRACT §10.2 B3/B4 行）：
//! B3：T01 worker runtime 以 Registry 元数据条目登记可见（不暴露为可调用
//! 工具：登记后置 lifecycle=DISABLED，001 词表内的不可运行态）；
//! B4：**已撤回**。原本测「T08 rtk 五子命令 Manifest 逐一过 P1-4 校验九条
//! 并登记」。产品决策已整体下线 5 个 `rip.evidence.rtk.*` 授权台账工具
//! （本项目定位为工具，不带交战授权门禁），manifest 文件与内核分支均已删除，
//! 被验实体不复存在，故该用例同步删除，不做「改个数字继续绿」的处理。
//! 取代它的验收面见 `crates/tool-registry/src/` 的九项校验单测与
//! `manifests/tools/` 下 15 个宿主原生安全工具的 `rp-tool register` 实跑。
//! toolkit 本体零修改：外仓 git status 对受保护源文件必须零输出。
//! 开发库副本：migrations/dev-b34-b3.db（*.db 已 gitignore，每次重建）。

use database::{migrate, DbPath, Pool, PoolConfig};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tool_registry::Registry;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn workspace_root() -> PathBuf {
    repo_root().parent().expect("workspace root").to_path_buf()
}

fn reset_dev_copy(name: &str) {
    let base = repo_root().join("migrations").join(name);
    for suffix in ["", "-wal", "-shm"] {
        let mut p = base.clone().into_os_string();
        p.push(suffix);
        let p = PathBuf::from(p);
        if p.exists() {
            std::fs::remove_file(&p).unwrap_or_else(|e| panic!("remove {}: {e}", p.display()));
        }
    }
}

fn fresh_registry(db_file: &str) -> Registry {
    reset_dev_copy(db_file);
    let pool = Pool::open(PoolConfig {
        path: DbPath::File(repo_root().join("migrations").join(db_file)),
        readonly: false,
        max_connections: 1,
        busy_timeout: Duration::from_secs(5),
    })
    .expect("open dev copy pool");
    migrate(&pool, &repo_root().join("migrations")).expect("migrations 001..005");
    Registry::open(pool)
}

fn load_manifest(name: &str) -> Value {
    let text = std::fs::read_to_string(
        repo_root()
            .join("manifests/tools")
            .join(format!("{name}.json")),
    )
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn b3_t01_metadata_entry_visible_but_not_dispatchable() {
    let reg = fresh_registry("dev-b34-b3.db");
    let t01 = load_manifest("rip.ops.worker-runtime");
    let r = reg.register(&t01).unwrap();
    assert_eq!(r.tool_id, "rip.ops.worker-runtime");
    assert_eq!(r.version, "0.0.0");

    // B3 口径：登记可见（discover 列出），随后置 DISABLED（不可派发）。
    let found = reg.discover().unwrap();
    assert!(found.iter().any(|t| t.tool_id == "rip.ops.worker-runtime"));

    reg.pool()
        .with_conn(|c| {
            c.execute(
                "UPDATE tool SET lifecycle = 'DISABLED', updated_at = ?1
                 WHERE tool_id = 'rip.ops.worker-runtime'",
                ["2026-11-09T00:00:00Z"],
            )
        })
        .unwrap();

    let d = reg.query("rip.ops.worker-runtime").unwrap();
    assert_eq!(
        d.tool.lifecycle, "DISABLED",
        "metadata entry must be DISABLED"
    );
    // 元数据可见：DISABLED 后仍在 discover 面。
    let found = reg.discover().unwrap();
    assert!(found.iter().any(|t| t.tool_id == "rip.ops.worker-runtime"));
}

/// toolkit 本体零修改：外仓 git status 对受保护源（src/、pyproject.toml、
/// LICENSE）必须零输出；缓目录（.pytest_cache/__pycache__）不属本体。
#[test]
fn b4_toolkit_sources_untouched() {
    // toolkit 是仓库父目录下的兄弟外仓（本机工作区布局，不入本仓库）：
    // CI 与新机器的 clone 旁没有该目录，按 V-9 跳过；toolkit 集成面在
    // 受控环境（本地验收）实测。
    if !workspace_root().join("toolkit").is_dir() {
        eprintln!(
            "SKIP: 兄弟外仓 toolkit/ 不在仓库父目录（本机工作区布局），B4 toolkit 集成面无法核对（V-9，受控环境端到端）"
        );
        return;
    }
    let output = Command::new("git")
        .args(["status", "--porcelain", "--", "toolkit/"])
        .current_dir(workspace_root())
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    for line in stdout.lines() {
        let touched = ["toolkit/src/", "toolkit/pyproject.toml", "toolkit/LICENSE"]
            .iter()
            .any(|p| line.contains(p));
        assert!(
            !touched,
            "protected toolkit source must not appear in git status: {line:?}"
        );
    }
    // 受保护源文件在位（防测试空转）。
    for p in [
        "toolkit/src/rtk/cli.py",
        "toolkit/src/rtk/auth.py",
        "toolkit/pyproject.toml",
        "toolkit/LICENSE",
    ] {
        assert!(workspace_root().join(p).is_file(), "missing: {p}");
    }
}
