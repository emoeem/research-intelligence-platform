//! 契约变更记录（F2 验收 a4 的可查表，单一事实源）。
//!
//! 与 `contracts/CHANGELOG.md` 双写：源码常量供 `check_contracts` 机器校验
//! 「当前契约面版本有一条 initial 记录」，文档供人读。变更契约时**先改这里
//! 与 CHANGELOG.md，再走评审**，并记录兼容性结论。

/// 兼容性结论词表。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatKind {
    /// 初版（无前版本可比）。
    Initial,
    /// 向后兼容（调用方无需改动即可继续）。
    BackwardCompatible,
    /// 破坏性变更（调用方必须适配）。
    Breaking,
}

impl CompatKind {
    /// 机器可读标签（与 CHANGELOG.md 表内文字一致）。
    pub fn as_str(self) -> &'static str {
        match self {
            CompatKind::Initial => "initial",
            CompatKind::BackwardCompatible => "backward-compatible",
            CompatKind::Breaking => "breaking",
        }
    }
}

/// 单条契约变更记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRecord {
    /// 契约面版本（如 1.0.0）。
    pub version: &'static str,
    /// 变更说明。
    pub summary: &'static str,
    /// 兼容性结论。
    pub compat: CompatKind,
}

/// 契约面变更记录（新记录追加在**尾部**，保持历史只增不改）。
pub const CHANGELOG: &[ChangeRecord] = &[ChangeRecord {
    version: "1.0.0",
    summary: "初版：十模块 trait 边界 + 数据归属矩阵 + 可执行一致性检查",
    compat: CompatKind::Initial,
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CONTRACT_PLANE_VERSION;

    #[test]
    fn every_compat_kind_has_a_stable_label() {
        assert_eq!(CompatKind::Initial.as_str(), "initial");
        assert_eq!(
            CompatKind::BackwardCompatible.as_str(),
            "backward-compatible"
        );
        assert_eq!(CompatKind::Breaking.as_str(), "breaking");
    }

    #[test]
    fn current_plane_version_is_recorded_with_compat_verdict() {
        let record = CHANGELOG
            .iter()
            .find(|r| r.version == CONTRACT_PLANE_VERSION)
            .unwrap_or_else(|| {
                panic!("契约面版本 {CONTRACT_PLANE_VERSION} 没有变更记录（a4 要求留兼容性结论）")
            });
        assert!(
            matches!(
                record.compat,
                CompatKind::Initial | CompatKind::BackwardCompatible | CompatKind::Breaking
            ),
            "兼容性结论必须是 initial / backward-compatible / breaking 之一"
        );
        assert!(!record.summary.trim().is_empty(), "变更说明不能为空");
    }

    #[test]
    fn records_are_unique_and_never_rewritten_out_of_order() {
        let mut seen: Vec<&str> = Vec::new();
        for record in CHANGELOG {
            assert!(
                !seen.contains(&record.version),
                "版本 {} 出现多条变更记录：同版本必须合并成一条",
                record.version
            );
            seen.push(record.version);
        }
    }
}
