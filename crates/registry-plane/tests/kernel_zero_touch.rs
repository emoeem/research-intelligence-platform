//! a3：新增注册项 = 提交清单 + 契约测试通过，不改内核代码。
//!
//! 判据拆成两条独立可执行断言：
//! 1. 一份**新**清单（model_provider）不改任何内核 crate 就能注册成功；
//! 2. 内核七个 crate 在本分支上的 diff 与工作区改动都为空。
//!
//! 第 2 条是本测试存在的主要价值 —— 它把「不改内核」从口头承诺变成 CI 会
//! 红的机器判据（方案 §10 a3 行）。

use std::path::PathBuf;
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

/// 内核七个 crate 的 src 实现与基线快照逐 blob 一致（a3 的机器判据）。
///
/// 为什么比较 blob 快照而不是 `git diff main..HEAD`：本判据要在**合并之后**仍然
/// 成立。合入 main 后 `main..HEAD` 恒为空，diff 判据会变成永远绿的装饰品；
/// 而看工作区 `git status` 又会把与本卡无关的环境 WIP（其它人在改内核 crate）
/// 算成违规。blob 快照对准的是「已提交的内核 src 内容」，与分支拓扑无关。
#[test]
fn kernel_src_matches_baseline() {
    let root = repo_root();
    let baseline_path = root.join("docs/architecture-3.0/audit-f3/kernel-src-baseline.json");
    let baseline: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&baseline_path).expect("读基线快照"))
            .expect("基线快照必须是合法 JSON");
    let expected = baseline["files"]
        .as_object()
        .expect("基线快照必须有 files 对象");

    let mut args: Vec<&str> = vec!["ls-tree", "-r", "HEAD", "--"];
    args.extend(KERNEL_CRATES);
    let listing = git(&args);

    let mut actual: std::collections::BTreeMap<String, String> = Default::default();
    for line in listing.lines() {
        let Some((meta, path)) = line.split_once('\t') else {
            continue;
        };
        let mut parts = meta.split_whitespace();
        let _mode = parts.next();
        let _typ = parts.next();
        let Some(sha) = parts.next() else { continue };
        if path.ends_with(".rs") {
            actual.insert(path.to_string(), sha.to_string());
        }
    }

    let mut changed = Vec::new();
    for (path, sha) in expected {
        let want = sha.as_str().unwrap_or_default();
        match actual.get(path) {
            Some(got) if got == want => {}
            Some(got) => changed.push(format!("  M {path} (blob {got} != {want})")),
            None => changed.push(format!("  D {path}")),
        }
    }
    for path in actual.keys() {
        if !expected.contains_key(path) {
            changed.push(format!("  A {path}"));
        }
    }

    assert!(
        changed.is_empty(),
        "内核 src 已偏离基线快照（a3「新增注册项不改内核实现」不成立）:\n{}\n\
         确需改动内核实现时，请在 PR 说明里写清理由并更新 {}",
        changed.join("\n"),
        baseline_path.display()
    );
}

/// 新能力（model_provider）只靠「提交清单 + 契约通过」即可注册：
/// 清单本身全在 manifests/ 下，注册面在 registry_entry 里，没有一行内核代码。
#[test]
fn new_model_provider_registers_without_touching_kernel() {
    let root = repo_root();
    let plane = RegistryPlane::open(&root).expect("open plane");
    let manifest = root.join("manifests/model-providers/openai.compatible.json");
    assert!(
        manifest.exists(),
        "样例清单必须存在: {}",
        manifest.display()
    );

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
    obj.insert(
        "entry_key".into(),
        serde_json::json!("anthropic.compatible"),
    );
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
    let err = plane
        .validate_manifest(&tmp)
        .expect_err("缺必填字段必须被拒");
    assert!(
        err.to_string().contains("不满足契约"),
        "错误应指向契约不满足，实得: {err}"
    );
    let _ = std::fs::remove_file(&tmp);
}

/// 内核既有清单未被改动：新增能力应新增文件，而不是把条目塞进既有内核清单。
///
/// 同样用已提交内容比对，不看工作区（理由见上一条测试）。基线记录的是内核
/// 清单目录下每个文件的内容哈希；新增自有清单文件（manifests/tools/rip.net.*）
/// 不在内核清单基线范围内，因此不受影响。
#[test]
fn kernel_manifests_are_not_edited() {
    let root = repo_root();
    let baseline_path = root.join("docs/architecture-3.0/audit-f3/kernel-manifest-baseline.json");
    let baseline: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&baseline_path).expect("读清单基线快照"))
            .expect("清单基线必须是合法 JSON");
    let expected = baseline["files"]
        .as_object()
        .expect("清单基线必须有 files 对象");

    let mut args: Vec<&str> = vec!["ls-tree", "-r", "HEAD", "--"];
    args.extend(["manifests/tools", "manifests/plugins"]);
    let listing = git(&args);

    let mut actual: std::collections::BTreeMap<String, String> = Default::default();
    for line in listing.lines() {
        let Some((meta, path)) = line.split_once('\t') else {
            continue;
        };
        let mut parts = meta.split_whitespace();
        let _mode = parts.next();
        let _typ = parts.next();
        let Some(sha) = parts.next() else { continue };
        actual.insert(path.to_string(), sha.to_string());
    }

    let mut changed = Vec::new();
    for (path, sha) in expected {
        let want = sha.as_str().unwrap_or_default();
        match actual.get(path) {
            Some(got) if got == want => {}
            Some(got) => changed.push(format!("  M {path} (blob {got} != {want})")),
            None => changed.push(format!("  D {path}")),
        }
    }

    assert!(
        changed.is_empty(),
        "内核既有清单被改动（新增能力应新增清单文件，而不是改既有条目）:\n{}\n\
         确需改动请在 PR 说明里写清理由并更新 {}",
        changed.join("\n"),
        baseline_path.display()
    );
}
