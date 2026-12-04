//! L1 契约面共享错误类型（纯 std 手写 Display，与 `domain::error` /
//! `context-broker::error` 同风格；锁定最少依赖集 DEC-001）。
//!
//! 十个 L1 模块的 trait 方法统一返回本类型；实现方把具体存储/编排错误折叠为
//! 消息，不向上层泄漏 `postgres::Error` / `rusqlite::Error` 等具体类型。

use std::fmt;

/// 契约面错误。所有十个 L1 模块的 trait 方法统一返回本类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContractError {
    /// 输入非法（缺字段、类型不符、越界）。
    Invalid {
        /// 抛出错误的模块名（如 `knowledge-store`）。
        module: &'static str,
        /// 拒绝原因。
        reason: String,
    },
    /// 目标不存在（读/改一个不存在的 id）。
    NotFound {
        /// 抛出错误的模块名。
        module: &'static str,
        /// 未命中的 id。
        id: String,
    },
    /// 版本相关失败（不支持的契约版本、不存在的 revision）。
    Version {
        /// 抛出错误的模块名。
        module: &'static str,
        /// 失败原因。
        reason: String,
    },
    /// 底层 IO/存储失败透传（实现方把具体错误折叠为消息）。
    Io {
        /// 抛出错误的模块名。
        module: &'static str,
        /// 失败原因。
        reason: String,
    },
}

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContractError::Invalid { module, reason } => {
                write!(f, "[{module}] invalid input: {reason}")
            }
            ContractError::NotFound { module, id } => {
                write!(f, "[{module}] not found: {id}")
            }
            ContractError::Version { module, reason } => {
                write!(f, "[{module}] version error: {reason}")
            }
            ContractError::Io { module, reason } => {
                write!(f, "[{module}] io error: {reason}")
            }
        }
    }
}

impl std::error::Error for ContractError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_each_variant_with_module_context() {
        let e = ContractError::Invalid {
            module: "knowledge-store",
            reason: "card.content must not be empty".to_string(),
        };
        assert!(
            e.to_string()
                .contains("[knowledge-store] invalid input: card.content"),
            "display: {e}"
        );
        let e = ContractError::NotFound {
            module: "memory",
            id: "mem-1".to_string(),
        };
        assert!(
            e.to_string().contains("[memory] not found: mem-1"),
            "display: {e}"
        );
    }
}
