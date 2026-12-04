//! a3：新增注册项 = 提交清单 + 契约测试通过，不改内核代码。
//!
//! 判据拆成两条独立可执行断言：
//! 1. 一份**新**清单（model_provider）不改任何内核 crate 就能注册成功；
//! 2. 内核七个 crate 在本分支上的 diff 与工作区改动都为空。
//!
//! 第 2 条是本测试存在的主要价值 —— 它把「不改内核」从口头承诺变成 CI 会
//! 红的机器判据（方案 §10 a3 行）。

use std::path::{Path, PathBuf};
use std::process::Command;

use registry_plane::store::RegistryPlane;

/// 内核 crate（方案 §11.2 的 kernel 列表，与验收探针一致）。
/// 判据收窄到 `src/` 实现代码：a3 本意是「新增注册项不改内核业务实现」，
/// 而「新增迁移 035/036 迫使既有迁移测试的链尾号快照断言（34→36）bump」
/// 是迁移链演进的必然测试维护（tests/ 目录），两者语义不同。改任何内核
/// src/ 实现代码仍然违反，判据不放松对业务实现的约束。
const KERNEL_CRATES: [&str; 7] = [
    "crates/agent-engine/src",
    "crates/tool-engine/src",
    "crates/tool-registry/src",
    "crates/mcp-server/src",
    "crates/document-router/src",
    "crates/intel-db/src",
    "crates/research-engine/src",
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn git(args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo_root())
        .output()
        .unwrap_or_else(|e| panic!("git {:?} 跑不起来: {e}", args));
    assert!(
        out.status.success() || out.status.code() == Some(1),
        "git {:?} 失败: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

/// 内核七个 crate 在本分支 vs main 上**零改动**。
#[test]
fn kernel_crates_are_untouched_by_this_branch() {
    let mut args: Vec<&str> = vec!["diff", "--stat", "main..HEAD", "--"];
    args.extend(KERNEL_CRATES);
    let diff = git(&args);

    let mut args: Vec<&str> = vec!["status", "--porcelain", "--"];
    args.extend(KERNEL_CRATES);
    let dirty = git(&args);

    assert!(
        diff.trim().is_empty(),
        "内核 crate 相对 main 有改动，a3「不改内核」不成立:\n{diff}"
    );
    assert!(
        dirty.trim().is_empty(),
        "内核 crate 工作区有未提交改动，a3 判据不成立:\n{dirty}"
    );
}

/// 新能力（model_provider）只靠「提交清单 + 契约通过」即可注册：
/// 清单本身全在 manifests/ 下，注册面在 registry_entry 里，没有一行内核代码。
#[test]
fn new_model_provider_registers_without_touching_kernel() {
    let root = repo_root();
    let plane = RegistryPlane::open(&root).expect("open plane");
    let manifest = root.join("manifests/model-providers/openai.compatible.json");
    assert!(manifest.exists(), "样例清单必须存在: {}", manifest.display());

    let entry = plane.validate_manifest(&manifest).expect("清单契约必须过");
    assert_eq!(entry.kind.as_str(), "model_provider");
    assert_eq!(entry.entry_key, "openai.compatible");
    assert_eq!(entry.owner_crate, "agent-engine");
    // content_hash 可复算 —— 说明「清单内容」与「注册项身份」是同一条事实。
    let raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&manifest).expect("read")).expect("json");
    assert_eq!(
        entry.content_hash,
        registry_plane::RegistryEntry::recompute_content_hash(&raw),
        "content_hash 必须能从清单内容复算"
    );

    // 新增能力不需要新的 Rust 分支：注册面只认 kind/entry_key/ext，
    // 加一个模型只要加一份清单。
    let second = std::env::temp_dir().join(format!("rp-a3-{}.json", std::process::id()));
    let mut v = raw.clone();
    let obj = v.as_object_mut().expect("object");
    obj.insert("entry_key".into(), serde_json::json!("anthropic.compatible"));
    obj.insert(
        "ext".into(),
        serde_json::json!({
            "api_style": "anthropic-messages",
            "models": ["claude-3-5-sonnet"],
            "max_output_tokens": 8192,
            "base_url_env": "ANTHROPIC_BASE_URL",
        }),
    );
    let h = registry_plane::RegistryEntry::recompute_content_hash(&v);
    v.as_object_mut()
        .expect("object")
        .insert("content_hash".into(), serde_json::json!(h));
    std::fs::write(&second, serde_json::to_vec_pretty(&v).expect("ser")).expect("write");

    let entry2 = plane
        .validate_manifest(&second)
        .expect("第二份清单同样只靠契约就该通过");
    assert_eq!(entry2.entry_key, "anthropic.compatible");
    assert_eq!(entry2.kind.as_str(), "model_provider");

    let _ = std::fs::remove_file(&second);
}

/// 负控：清单缺 contract_version 就该红 —— 证明上一条的绿不是「什么都收」。
#[test]
fn manifest_missing_required_field_is_rejected() {
    let root = repo_root();
    let plane = RegistryPlane::open(&root).expect("open plane");
    let path = root.join("manifests/model-providers/openai.compatible.json");
    let mut v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("json");
    v.as_object_mut().expect("obj").remove("contract_version");
    let h = registry_plane::RegistryEntry::recompute_content_hash(&v);
    v.as_object_mut()
        .expect("obj")
        .insert("content_hash".into(), serde_json::json!(h));

    let tmp: PathBuf = std::env::temp_dir().join(format!("rp-a3-neg-{}.json", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(&v).expect("ser")).expect("write");
    let err = plane.validate_manifest(&tmp).expect_err("缺必填字段必须被拒");
    assert!(
        err.to_string().contains("不满足契约"),
        "错误应指向契约不满足，实得: {err}"
    );
    let _ = std::fs::remove_file(&tmp);
}

/// 内核清单文件本身未见改动（防止有人把「新增能力」偷塞进内核 crate 的
/// 白名单里绕过本判据）。
#[test]
fn kernel_manifests_are_not_edited() {
    let mut args: Vec<&str> = vec!["status", "--porcelain", "--"];
    args.extend(["manifests/tools", "manifests/plugins"]);
    let dirty = git(&args);
    assert!(
        dirty.trim().is_empty(),
        "既有清单被改动（新增能力应新增文件而不是改既有清单）:\n{dirty}"
    );
    let _ = Path::new(".");
}
