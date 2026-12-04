//! L2 Capability Plane 注册面（F3，方案稿 A：数据库注册面）。
//!
//! 职责边界（方案 §1.3）：
//! - **本 crate 是注册面**：九类注册项的统一元数据、生命周期、启停灰度、
//!   审计留痕、能力发现与对账；
//! - **不是执行面**：工具怎么跑仍由 tool-engine / mcp-server 决定，本 crate
//!   只回答「有哪些、能不能调、改过什么」；
//! - **不是第二套事实体系**：`authority='external'` 的四类（tool / plugin /
//!   skill / workflow）业务字段仍以原表为唯一事实源，本 crate 只存注册元数据
//!   + locator，一致性靠 [`reconcile`] 校验而非双写。
//!
//! 模块地图：
//! - [`model`]：公共字段与九类枚举、`content_hash` 复算；
//! - [`contract`]：`schemas/registry-entry/v1.json` 的载入与实例校验；
//! - [`store`]：注册 / 升级 / 下线 / 灰度四动作 + 同事务审计；
//! - [`rollout`]：灰度分流的纯函数（§7.2 分流契约）；
//! - [`authz`]：调用方鉴权的二维判定（§3.4）；
//! - [`reconcile`]：清单 ↔ 注册面 ↔ 原表的单向派生对账；
//! - [`connector`]：Connector Hub 对外契约的实现侧。
#![forbid(unsafe_code)]

pub mod authz;
pub mod connector;
pub mod contract;
pub mod model;
pub mod reconcile;
pub mod rollout;
pub mod store;

pub use model::{Kind, Lifecycle, RegistryEntry, RegistryError};

/// 注册面审计动作词形（方案 §8.4）。
///
/// 与触发器里的字面量同源：`036_registry_audit_hooks.sql` 写死同样的四个
/// 字符串，改这里必须同步改迁移，反之亦然（`audit_query` 测试会红）。
pub mod registry_actions {
    /// 新增注册项（含首版登记、以及 reconcile 派生出的补登记）。
    pub const REGISTER: &str = "registry.register";
    /// 版本升级（同一 `(kind, entry_key)` 发布更高的 semver）。
    pub const UPGRADE: &str = "registry.upgrade";
    /// 下线（lifecycle 进 `RETIRED` 终态）。
    pub const RETIRE: &str = "registry.retire";
    /// 启停与灰度变更（`rollout_stage` / `rollout_percent`）。
    pub const ROLLOUT: &str = "registry.rollout";
    /// 除上述外的元数据变更（governance / trust_level / owner_crate 等）。
    pub const UPDATE: &str = "registry.update";
}

/// 注册项在审计事件里的 `entity_type`（统一族，便于一次性查全）。
pub const AUDIT_ENTITY_TYPE: &str = "registry_entry";

/// 审计里标识「这行是触发器写的」的 `detail.source` 取值。
///
/// 查询层据此去重：同一次变更会有一条 `source='trigger'`（触发器兜底，
/// 拿不到应用层 actor）和一条 `source='app'`（带真实 actor），展示与统计
/// 都只认后者，但前者必须留着——它是「绕过 CLI 直写也漏不掉」的证据。
pub const AUDIT_SOURCE_TRIGGER: &str = "trigger";

/// 审计里标识「这行是应用层写的」的 `detail.source` 取值。
pub const AUDIT_SOURCE_APP: &str = "app";
