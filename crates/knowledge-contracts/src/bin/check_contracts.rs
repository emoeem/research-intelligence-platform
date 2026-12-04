//! 契约一致性检查二进制（F2 验收 a5 的可执行检查）。
//!
//! 运行：`cargo run -p knowledge-contracts --bin check_contracts`
//! 零人工比对：把 [`knowledge_contracts::CONTRACTS`]（代码里的版本号与方法清单）
//! 与 [`knowledge_contracts::contract_docs`]（`include_str!` 嵌入的契约文档）逐条
//! 交叉核对。任何一条不一致都以非零退出码 + 具体报错收尾。
//!
//! 检查项：
//! 1. 十个模块一个不少（代码与文档双侧）；
//! 2. 文档 `**契约版本**` == 代码 `VERSION`；
//! 3. 文档 `方法清单：` 行含代码 `methods` 的每个方法名；
//! 4. 五个必需章节齐全（职责声明 / 对外接口契约 / 输入 / 状态与数据归属 /
//!    不负责什么）；
//! 5. 变更记录双写一致：`changelog::CHANGELOG`（代码）每条都在
//!    `contracts/CHANGELOG.md`（文档）里出现，且当前契约面版本有记录、
//!    兼容性结论属于 `initial` / `backward-compatible` / `breaking`。

use knowledge_contracts::changelog::CHANGELOG;
use knowledge_contracts::{contract_docs, CONTRACTS, CONTRACT_PLANE_VERSION};

const REQUIRED_SECTIONS: &[&str] = &[
    "## 职责声明",
    "## 对外接口契约",
    "## 输入 / 输出",
    "## 状态与数据归属",
    "## 不负责什么",
];

const CHANGELOG_DOC: &str = include_str!("../../contracts/CHANGELOG.md");

fn main() {
    let mut failures: Vec<String> = Vec::new();
    let docs = contract_docs();

    // 1. 双侧数量一致。
    if CONTRACTS.len() != 10 {
        failures.push(format!("代码侧契约数 = {}，期望 10", CONTRACTS.len()));
    }
    if docs.len() != 10 {
        failures.push(format!("文档侧契约数 = {}，期望 10", docs.len()));
    }

    for spec in CONTRACTS {
        let Some((_, doc)) = docs.iter().find(|(m, _)| *m == spec.module) else {
            failures.push(format!("[{}] 契约文档缺失", spec.module));
            continue;
        };

        // 2. 版本一致。
        let version_marker = format!("**契约版本**：{}", spec.version);
        if !doc.contains(&version_marker) {
            failures.push(format!(
                "[{}] 文档版本标记 `{}` 未找到（代码版本 = {}）",
                spec.module, version_marker, spec.version
            ));
        }

        // 3. 方法清单含每个方法名。
        let Some(list_line) = doc.lines().find(|l| l.starts_with("方法清单：")) else {
            failures.push(format!("[{}] 缺「方法清单：」行", spec.module));
            continue;
        };
        for m in spec.methods {
            if !list_line.contains(&format!("`{m}`")) {
                failures.push(format!(
                    "[{}] 方法 `{}` 未出现在方法清单行：{}",
                    spec.module, m, list_line
                ));
            }
        }

        // 4. 五个必需章节齐全。
        for section in REQUIRED_SECTIONS {
            if !doc.contains(section) {
                failures.push(format!("[{}] 缺章节 `{}`", spec.module, section));
            }
        }
    }

    // 5. 变更记录：代码常量与文档表双写一致，当前版本有记录。
    if CHANGELOG.is_empty() {
        failures.push("变更记录为空：至少要有当前契约面版本的一条记录".to_string());
    }
    for record in CHANGELOG {
        let row = format!("| {} |", record.version);
        if !CHANGELOG_DOC.contains(&row) {
            failures.push(format!(
                "变更记录 `{}` 只在 src/changelog.rs 里，contracts/CHANGELOG.md 缺该版本行",
                record.version
            ));
        }
        if !CHANGELOG_DOC.contains(record.compat.as_str()) {
            failures.push(format!(
                "变更记录 `{}` 的兼容性结论 `{}` 未出现在 contracts/CHANGELOG.md",
                record.version,
                record.compat.as_str()
            ));
        }
        if !CHANGELOG_DOC.contains(record.summary) {
            failures.push(format!(
                "变更记录 `{}` 的变更说明与 contracts/CHANGELOG.md 不一致",
                record.version
            ));
        }
    }
    if !CHANGELOG
        .iter()
        .any(|r| r.version == CONTRACT_PLANE_VERSION)
    {
        failures.push(format!(
            "契约面版本 {} 在变更记录表里没有对应记录（a4 要求每次变更留兼容性结论）",
            CONTRACT_PLANE_VERSION
        ));
    }

    if failures.is_empty() {
        println!(
            "check_contracts: OK —— {} 个模块契约版本/方法/章节全部一致（契约面 {}，变更记录 {} 条）",
            CONTRACTS.len(),
            CONTRACT_PLANE_VERSION,
            CHANGELOG.len()
        );
    } else {
        eprintln!("check_contracts: FAIL —— {} 处不一致：", failures.len());
        for f in &failures {
            eprintln!("  - {f}");
        }
        std::process::exit(1);
    }
}
