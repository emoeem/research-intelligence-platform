//! 注册面写入路径（方案 §4.1 注册六步 + §4.4 灰度 append-only + §5.1 并发）。
//!
//! 六个动作全部走同一个事务：写 `registry_entry`（+ ext）→ 写灰度流水（若动作
//! 涉及）→ 审计同事务提交。任一步失败即整体回滚，「登记了但没留痕」「留痕了
//! 但没登记」都不可能发生。
//!
//! 为什么不用 [`audit_engine::AuditEngine::emit`]：它内部走 `pool.get()` 借
//! 新连接（`crates/audit-engine/src/lib.rs:181`），落在事务外。本 crate 因此
//! 自带 [`emit_in_tx`]——SQL 与 audit-engine 的 `insert` 逐列对齐（ts/actor/
//! action/entity_type/entity_id/correlation_id/trace_id/detail/permission_level/
//! source_system/source_pk + created_at/updated_at/schema_version），差别只在
//! 「用调用方的事务连接」而不是池。

use std::path::Path;

use database::rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::model::{RegistryEntry, RegistryError, RolloutStage};
use crate::{AUDIT_ENTITY_TYPE, AUDIT_SOURCE_APP, AUDIT_SOURCE_TRIGGER};

/// 注册面句柄（持有 schema，避免每次动作都读盘）。
pub struct RegistryPlane {
    schema: Value,
    root: std::path::PathBuf,
}

/// 一次写入的结果（CLI 直接把它序列化成单行 JSON）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryWrite {
    /// 注册项 ID（`<kind>:<entry_key>@<version>`）。
    pub entry_id: String,
    /// 本次动作的审计词形（[`crate::registry_actions`]）。
    pub action: String,
    /// 落库后该行的 lifecycle。
    pub lifecycle: String,
    /// 落库后该行的 rollout 阶段。
    pub rollout_stage: String,
    /// 落库后该行的 rollout 百分比。
    pub rollout_percent: i64,
    /// 本次写入的审计行 ID（应用层那条）。
    pub audit_event_id: i64,
}

/// 一次灰度变更的完整入参（[`RegistryPlane::set_rollout`] 的载荷）。
///
/// 独立成结构体而非裸参数：`reason` 与 `actor` 相邻且同为 `&str`，
/// 位置传参时一次手滑就会把理由写成操作人、操作人写成理由，
/// 落进 append-only 的审计流水后无法纠正。
#[derive(Debug, Clone)]
pub struct RolloutChange<'a> {
    /// 目标注册项 ID（`<kind>:<entry_key>@<version>`）。
    pub entry_id: &'a str,
    /// 目标灰度阶段。
    pub stage: RolloutStage,
    /// 目标流量百分比（`0..=100`）。
    pub percent: i64,
    /// 变更理由（非空；进审计行）。
    pub reason: &'a str,
    /// 操作人（进审计行）。
    pub actor: &'a str,
    /// 关联 ID（可选；跨系统追溯用）。
    pub correlation_id: Option<&'a str>,
}

impl RegistryPlane {
    /// 载入契约文件（`schemas/registry-entry/v1.json`）。
    pub fn open(root: &Path) -> Result<Self, RegistryError> {
        let schema = crate::contract::load_contract(root)?;
        crate::contract::check_contract_document(&schema)?;
        Ok(Self {
            schema,
            root: root.to_path_buf(),
        })
    }

    /// 仓库根（CLI 做相对路径解析用）。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 已载入的注册契约 schema（`reconcile` 与 CLI 复用同一份，避免重复读盘）。
    pub fn schema(&self) -> &Value {
        &self.schema
    }

    /// 校验但**不写库**：就是 a3 里「提交注册项 + 契约测试通过」的前半句。
    pub fn validate_manifest(&self, manifest: &Path) -> Result<RegistryEntry, RegistryError> {
        let value = crate::contract::load_manifest(manifest)?;
        crate::contract::parse_entry(&self.schema, &value)
    }

    /// 校验一份已在内存里的清单值（测试与 `reconcile --derive` 复用，
    /// 免去为每个用例落一个临时文件）。
    pub fn validate_manifest_value(&self, value: &Value) -> Result<RegistryEntry, RegistryError> {
        crate::contract::parse_entry(&self.schema, value)
    }

    /// 注册（新增）一个注册项。
    ///
    /// 六步（方案 §4.1）：契约 → 版本可比 → 事务内重查版本（修 TOCTOU）→
    /// 写 entry + ext → 写灰度流水（stage 沿用 manifest）→ 同事务审计。
    pub fn register(
        &self,
        conn: &Connection,
        entry: RegistryEntry,
    ) -> Result<RegistryWrite, RegistryError> {
        self.register_with_audit(conn, entry, "registry-plane", None)
    }

    /// 带 actor 的注册（CLI 传 `--actor`，缺省 `registry-plane`）。
    pub fn register_with_audit(
        &self,
        conn: &Connection,
        entry: RegistryEntry,
        actor: &str,
        correlation_id: Option<&str>,
    ) -> Result<RegistryWrite, RegistryError> {
        // 版本严格递增必须在事务内重查：事务外读会与并发写形成 TOCTOU
        // （方案 §5.1，既有 tool-registry::validate::check_version_comparable
        // 就是事务外读的旧实现）。
        check_version_comparable_in_tx(
            conn,
            entry.kind.as_str(),
            &entry.entry_key,
            &entry.version,
        )?;

        insert_entry_row(conn, &entry)?;
        insert_ext_rows(conn, &entry)?;

        // 首次登记也要落一条灰度流水：真相在流水里，entry.rollout_* 只是快照。
        insert_rollout_row(
            conn,
            &entry.entry_id,
            entry.rollout_stage,
            entry.rollout_percent,
            "register",
            actor,
        )?;

        let audit_id = emit_in_tx(
            conn,
            actor,
            crate::registry_actions::REGISTER,
            &entry.entry_id,
            correlation_id,
            &entry_detail(&entry, None, None, AUDIT_SOURCE_APP),
            Some(entry.permission_level.as_str()),
            Some(&entry.source_system),
            Some(&entry.entry_id),
        )?;

        Ok(RegistryWrite {
            entry_id: entry.entry_id,
            action: crate::registry_actions::REGISTER.to_string(),
            lifecycle: entry.lifecycle.as_str().to_string(),
            rollout_stage: entry.rollout_stage.as_str().to_string(),
            rollout_percent: entry.rollout_percent,
            audit_event_id: audit_id,
        })
    }

    /// 升级：同 `(kind, entry_key)` 发布更高 semver，旧行进 `superseded` 语义
    /// （本表用 `supersedes` 反向指认，不删旧行）。
    pub fn upgrade(
        &self,
        conn: &Connection,
        entry: RegistryEntry,
        actor: &str,
        correlation_id: Option<&str>,
    ) -> Result<RegistryWrite, RegistryError> {
        let previous = latest_version_in_tx(conn, entry.kind.as_str(), &entry.entry_key)?;
        let Some((prev_id, prev_version)) = previous else {
            // 没有前序版本就当新增处理（首版路径，与 register 同语义）。
            return self.register_with_audit(conn, entry, actor, correlation_id);
        };
        if !is_greater(&entry.version, &prev_version) {
            return Err(RegistryError::Version(format!(
                "version {} is not greater than existing version {} (duplicate or downgrade, 6.2 semver)",
                entry.version, prev_version
            )));
        }
        // 未显式给 supersedes 时自动指向上一版。
        let e = if entry.supersedes.is_none() {
            RegistryEntry {
                supersedes: Some(prev_id),
                ..entry
            }
        } else {
            entry
        };
        insert_entry_row(conn, &e)?;
        insert_ext_rows(conn, &e)?;
        insert_rollout_row(
            conn,
            &e.entry_id,
            e.rollout_stage,
            e.rollout_percent,
            "upgrade",
            actor,
        )?;
        let audit_id = emit_in_tx(
            conn,
            actor,
            crate::registry_actions::UPGRADE,
            &e.entry_id,
            correlation_id,
            &entry_detail(&e, Some(&prev_version), Some(&e.version), AUDIT_SOURCE_APP),
            Some(e.permission_level.as_str()),
            Some(&e.source_system),
            Some(&e.entry_id),
        )?;
        Ok(RegistryWrite {
            entry_id: e.entry_id,
            action: crate::registry_actions::UPGRADE.to_string(),
            lifecycle: e.lifecycle.as_str().to_string(),
            rollout_stage: e.rollout_stage.as_str().to_string(),
            rollout_percent: e.rollout_percent,
            audit_event_id: audit_id,
        })
    }

    /// 下线：lifecycle → `RETIRED`，灰度 → `retired`，追加流水并留痕。
    pub fn retire(
        &self,
        conn: &Connection,
        entry_id: &str,
        actor: &str,
        reason: &str,
        correlation_id: Option<&str>,
    ) -> Result<RegistryWrite, RegistryError> {
        if reason.trim().is_empty() {
            return Err(RegistryError::Contract("retire 需要非空 reason".into()));
        }
        let current = load_entry(conn, entry_id)?
            .ok_or_else(|| RegistryError::NotFound(format!("registry_entry `{entry_id}`")))?;

        conn.execute(
            "UPDATE registry_entry
                SET lifecycle = 'RETIRED', rollout_stage = 'retired', rollout_percent = 0,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE entry_id = ?1",
            [entry_id],
        )?;
        insert_rollout_row(conn, entry_id, RolloutStage::Retired, 0, reason, actor)?;
        let audit_id = emit_in_tx(
            conn,
            actor,
            crate::registry_actions::RETIRE,
            entry_id,
            correlation_id,
            &json!({
                "kind": current.kind.as_str(),
                "entry_key": current.entry_key,
                "version": current.version,
                "from_lifecycle": current.lifecycle.as_str(),
                "to_lifecycle": "RETIRED",
                "reason": reason,
                "source": AUDIT_SOURCE_APP,
            })
            .to_string(),
            Some(current.permission_level.as_str()),
            Some(&current.source_system),
            Some(entry_id),
        )?;
        Ok(RegistryWrite {
            entry_id: entry_id.to_string(),
            action: crate::registry_actions::RETIRE.to_string(),
            lifecycle: "RETIRED".into(),
            rollout_stage: "retired".into(),
            rollout_percent: 0,
            audit_event_id: audit_id,
        })
    }

    /// 启停与灰度：把 stage/percent 写进快照列 + 追加一条流水。
    ///
    /// 事务内先撤销该 entry 上一条未撤销流水（`revoked_at`），再插新行——
    /// 历史不删不改进（append-only，方案 §4.4）。
    ///
    /// 参数收进 [`RolloutChange`]：`reason` / `actor` 两个相邻 `&str` 靠位置区分
    /// 极易互换（互换后审计行的理由字段会写成操作人），用命名结构体把语义钉在
    /// 字段名上，同时把参数个数收敛到 clippy 阈值内。
    pub fn set_rollout(
        &self,
        conn: &Connection,
        change: RolloutChange<'_>,
    ) -> Result<RegistryWrite, RegistryError> {
        let RolloutChange {
            entry_id,
            stage,
            percent,
            reason,
            actor,
            correlation_id,
        } = change;
        if !(0..=100).contains(&percent) {
            return Err(RegistryError::Contract(format!(
                "rollout_percent {percent} 越界（0..=100）"
            )));
        }
        if stage == RolloutStage::On && percent != 100 {
            return Err(RegistryError::Contract(
                "stage=on 要求 rollout_percent=100（全量才叫 on）".into(),
            ));
        }
        if matches!(stage, RolloutStage::Off | RolloutStage::Retired) && percent != 0 {
            return Err(RegistryError::Contract(format!(
                "stage={} 要求 rollout_percent=0",
                stage.as_str()
            )));
        }
        if reason.trim().is_empty() {
            return Err(RegistryError::Contract(
                "rollout 变更需要非空 reason".into(),
            ));
        }
        let current = load_entry(conn, entry_id)?
            .ok_or_else(|| RegistryError::NotFound(format!("registry_entry `{entry_id}`")))?;
        if current.lifecycle == crate::model::Lifecycle::Retired {
            return Err(RegistryError::Contract(format!(
                "`{entry_id}` 已 RETIRED，终态不可再改灰度"
            )));
        }

        conn.execute(
            "UPDATE registry_entry_rollout
                SET revoked_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE entry_id = ?1 AND revoked_at IS NULL",
            [entry_id],
        )?;
        insert_rollout_row(conn, entry_id, stage, percent, reason, actor)?;
        conn.execute(
            "UPDATE registry_entry
                SET rollout_stage = ?2, rollout_percent = ?3,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
              WHERE entry_id = ?1",
            database::rusqlite::params![entry_id, stage.as_str(), percent],
        )?;

        let audit_id = emit_in_tx(
            conn,
            actor,
            crate::registry_actions::ROLLOUT,
            entry_id,
            correlation_id,
            &json!({
                "kind": current.kind.as_str(),
                "entry_key": current.entry_key,
                "version": current.version,
                "from_rollout_stage": current.rollout_stage.as_str(),
                "to_rollout_stage": stage.as_str(),
                "from_rollout_percent": current.rollout_percent,
                "to_rollout_percent": percent,
                "reason": reason,
                "source": AUDIT_SOURCE_APP,
            })
            .to_string(),
            Some(current.permission_level.as_str()),
            Some(&current.source_system),
            Some(entry_id),
        )?;

        Ok(RegistryWrite {
            entry_id: entry_id.to_string(),
            action: crate::registry_actions::ROLLOUT.to_string(),
            lifecycle: current.lifecycle.as_str().to_string(),
            rollout_stage: stage.as_str().to_string(),
            rollout_percent: percent,
            audit_event_id: audit_id,
        })
    }
}

/// 同事务审计写入。SQL 与 `crates/audit-engine/src/lib.rs:186` 逐列对齐，
/// 唯一差别是使用调用方的 `Connection`（可能是事务）。
#[allow(clippy::too_many_arguments)]
pub fn emit_in_tx(
    conn: &Connection,
    actor: &str,
    action: &str,
    entity_id: &str,
    correlation_id: Option<&str>,
    detail: &str,
    permission_level: Option<&str>,
    source_system: Option<&str>,
    source_pk: Option<&str>,
) -> Result<i64, RegistryError> {
    if actor.trim().is_empty() {
        return Err(RegistryError::Contract("actor must not be empty".into()));
    }
    if action.trim().is_empty() {
        return Err(RegistryError::Contract("action must not be empty".into()));
    }
    conn.execute(
        "INSERT INTO audit_event (ts, actor, action, entity_type, entity_id,
                                  correlation_id, trace_id, detail, permission_level,
                                  source_system, source_pk, created_at, updated_at,
                                  schema_version)
         VALUES (strftime('%Y-%m-%dT%H:%M:%fZ','now'), ?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8, ?9,
                 strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                 strftime('%Y-%m-%dT%H:%M:%fZ','now'), 1)",
        database::rusqlite::params![
            actor,
            action,
            AUDIT_ENTITY_TYPE,
            entity_id,
            correlation_id,
            detail,
            permission_level,
            source_system,
            source_pk
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

fn entry_detail(
    entry: &RegistryEntry,
    from: Option<&str>,
    to: Option<&str>,
    source: &str,
) -> String {
    json!({
        "kind": entry.kind.as_str(),
        "entry_key": entry.entry_key,
        "version": entry.version,
        "from_version": from,
        "to_version": to.unwrap_or(entry.version.as_str()),
        "authority": entry.authority.as_str(),
        "lifecycle": entry.lifecycle.as_str(),
        "source": source,
    })
    .to_string()
}

fn insert_entry_row(conn: &Connection, e: &RegistryEntry) -> Result<(), RegistryError> {
    conn.execute(
        "INSERT INTO registry_entry (
             entry_id, kind, entry_key, version, contract_version, authority,
             lifecycle, governance, trust_level, permission_level, owner_crate,
             contract_ref, manifest_ref, content_hash, supersedes, rollout_stage,
             rollout_percent, source_system, source_pk, created_at, updated_at,
             schema_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                 ?17, ?18, ?19, ?20, ?21, ?22)",
        database::rusqlite::params![
            e.entry_id,
            e.kind.as_str(),
            e.entry_key,
            e.version,
            e.contract_version,
            e.authority.as_str(),
            e.lifecycle.as_str(),
            e.governance.as_str(),
            e.trust_level.as_str(),
            e.permission_level.as_str(),
            e.owner_crate,
            e.contract_ref,
            e.manifest_ref,
            e.content_hash,
            e.supersedes,
            e.rollout_stage.as_str(),
            e.rollout_percent,
            e.source_system,
            e.source_pk,
            e.created_at,
            e.updated_at,
            e.schema_version,
        ],
    )
    .map_err(|err| map_insert_err(err, e))?;
    Ok(())
}

/// 把 SQLite 约束冲突翻译成带语义的错误（CLI 报错要能读懂）。
fn map_insert_err(err: database::rusqlite::Error, e: &RegistryEntry) -> RegistryError {
    let msg = err.to_string();
    if msg.contains("UNIQUE constraint failed") {
        return RegistryError::Version(format!(
            "`{}:{}@{}` 已存在（UNIQUE(kind, entry_key, version)）；重发请升版本并用 supersedes 指向旧版",
            e.kind.as_str(),
            e.entry_key,
            e.version
        ));
    }
    if msg.contains("CHECK constraint failed") {
        return RegistryError::Contract(format!("DB CHECK 拒绝写入：{msg}"));
    }
    RegistryError::Db(msg)
}

pub fn insert_ext_rows(conn: &Connection, e: &RegistryEntry) -> Result<(), RegistryError> {
    for (k, v) in e.ext_pairs() {
        conn.execute(
            "INSERT INTO registry_entry_ext (entry_id, ext_key, ext_value_json, schema_version)
             VALUES (?1, ?2, ?3, 1)",
            database::rusqlite::params![e.entry_id, k, v],
        )?;
    }
    Ok(())
}

fn insert_rollout_row(
    conn: &Connection,
    entry_id: &str,
    stage: RolloutStage,
    percent: i64,
    reason: &str,
    actor: &str,
) -> Result<(), RegistryError> {
    conn.execute(
        "INSERT INTO registry_entry_rollout (entry_id, stage, percent, reason, by_actor,
                                             effective_at, schema_version)
         VALUES (?1, ?2, ?3, ?4, ?5, strftime('%Y-%m-%dT%H:%M:%fZ','now'), 1)",
        database::rusqlite::params![entry_id, stage.as_str(), percent, reason, actor],
    )?;
    Ok(())
}

/// 事务内版本比较（修 §5.1 的 TOCTOU）：同 `(kind, entry_key)` 的所有既有
/// 版本都必须严格小于新版本。
pub fn check_version_comparable_in_tx(
    conn: &Connection,
    kind: &str,
    entry_key: &str,
    version: &str,
) -> Result<(), RegistryError> {
    let new_v = semver::Version::parse(version).map_err(|_| {
        RegistryError::Version(format!("version {version:?} is not X.Y.Z numeric semver"))
    })?;
    let mut stmt = conn.prepare(
        "SELECT version FROM registry_entry WHERE kind = ?1 AND entry_key = ?2 ORDER BY version",
    )?;
    let rows = stmt.query_map(database::rusqlite::params![kind, entry_key], |r| {
        r.get::<_, String>(0)
    })?;
    for r in rows {
        let existing = r?;
        if let Ok(old) = semver::Version::parse(&existing) {
            if old >= new_v {
                return Err(RegistryError::Version(format!(
                    "version {version} is not greater than existing version {existing} (duplicate or downgrade, 6.2 semver)"
                )));
            }
        }
    }
    Ok(())
}

fn is_greater(new: &str, old: &str) -> bool {
    match (semver::Version::parse(new), semver::Version::parse(old)) {
        (Ok(a), Ok(b)) => a > b,
        _ => false,
    }
}

/// 同 `(kind, entry_key)` 的最新版本（按 semver 语义取最大，不按字典序）。
pub fn latest_version_in_tx(
    conn: &Connection,
    kind: &str,
    entry_key: &str,
) -> Result<Option<(String, String)>, RegistryError> {
    let mut stmt = conn.prepare(
        "SELECT entry_id, version FROM registry_entry WHERE kind = ?1 AND entry_key = ?2",
    )?;
    let rows = stmt.query_map(database::rusqlite::params![kind, entry_key], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut best: Option<(String, semver::Version)> = None;
    for r in rows {
        let (id, v) = r?;
        if let Ok(parsed) = semver::Version::parse(&v) {
            match &best {
                Some((_, b)) if *b >= parsed => {}
                _ => best = Some((id, parsed)),
            }
        }
    }
    Ok(best.map(|(id, v)| (id, v.to_string())))
}

/// 载入单条注册项。
pub fn load_entry(
    conn: &Connection,
    entry_id: &str,
) -> Result<Option<RegistryEntry>, RegistryError> {
    let row = conn
        .query_row(
            "SELECT entry_id, kind, entry_key, version, contract_version, authority,
                    lifecycle, governance, trust_level, permission_level, owner_crate,
                    contract_ref, manifest_ref, content_hash, supersedes, rollout_stage,
                    rollout_percent, source_system, source_pk, created_at, updated_at,
                    schema_version
               FROM registry_entry WHERE entry_id = ?1",
            [entry_id],
            row_to_entry,
        )
        .optional()?;
    match row {
        None => Ok(None),
        Some(mut e) => {
            e.ext = load_ext(conn, entry_id)?;
            Ok(Some(e))
        }
    }
}

/// 列出注册项（按 kind / lifecycle / rollout_stage 过滤，NULL 表示不限）。
pub fn list_entries(
    conn: &Connection,
    kind: Option<&str>,
    lifecycle: Option<&str>,
    rollout_stage: Option<&str>,
) -> Result<Vec<RegistryEntry>, RegistryError> {
    let mut stmt = conn.prepare(
        "SELECT entry_id, kind, entry_key, version, contract_version, authority,
                lifecycle, governance, trust_level, permission_level, owner_crate,
                contract_ref, manifest_ref, content_hash, supersedes, rollout_stage,
                rollout_percent, source_system, source_pk, created_at, updated_at,
                schema_version
           FROM registry_entry
          WHERE (?1 IS NULL OR kind = ?1)
            AND (?2 IS NULL OR lifecycle = ?2)
            AND (?3 IS NULL OR rollout_stage = ?3)
          ORDER BY kind, entry_key, version",
    )?;
    let rows = stmt.query_map(
        database::rusqlite::params![kind, lifecycle, rollout_stage],
        row_to_entry,
    )?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    drop(stmt);
    for e in &mut out {
        e.ext = load_ext(conn, &e.entry_id)?;
    }
    Ok(out)
}

fn load_ext(conn: &Connection, entry_id: &str) -> Result<Value, RegistryError> {
    let mut stmt =
        conn.prepare("SELECT ext_key, ext_value_json FROM registry_entry_ext WHERE entry_id = ?1 ORDER BY ext_key")?;
    let rows = stmt.query_map([entry_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut map = serde_json::Map::new();
    for r in rows {
        let (k, v) = r?;
        map.insert(k, serde_json::from_str(&v).unwrap_or(Value::Null));
    }
    Ok(Value::Object(map))
}

/// 行 → 注册项（`reconcile` 需要跨模块复用同一套列序映射）。
pub fn row_to_entry_public(
    row: &database::rusqlite::Row<'_>,
) -> database::rusqlite::Result<RegistryEntry> {
    row_to_entry(row)
}

fn row_to_entry(row: &database::rusqlite::Row<'_>) -> database::rusqlite::Result<RegistryEntry> {
    use crate::model::{
        Authority, Governance, Lifecycle, PermissionLevel, RolloutStage, TrustLevel,
    };
    let kind_s: String = row.get(1)?;
    let life_s: String = row.get(6)?;
    let gov_s: String = row.get(7)?;
    let trust_s: String = row.get(8)?;
    let perm_s: String = row.get(9)?;
    let auth_s: String = row.get(5)?;
    let stage_s: String = row.get(15)?;
    let to_err = |e: RegistryError| {
        database::rusqlite::Error::FromSqlConversionFailure(
            0,
            database::rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                e.to_string(),
            )),
        )
    };
    Ok(RegistryEntry {
        entry_id: row.get(0)?,
        kind: crate::model::Kind::parse(&kind_s).map_err(to_err)?,
        entry_key: row.get(2)?,
        version: row.get(3)?,
        contract_version: row.get(4)?,
        authority: Authority::parse(&auth_s).map_err(to_err)?,
        lifecycle: Lifecycle::parse(&life_s).map_err(to_err)?,
        governance: Governance::parse(&gov_s).map_err(to_err)?,
        trust_level: TrustLevel::parse(&trust_s).map_err(to_err)?,
        permission_level: PermissionLevel::parse(&perm_s).map_err(to_err)?,
        owner_crate: row.get(10)?,
        contract_ref: row.get(11)?,
        manifest_ref: row.get(12)?,
        content_hash: row.get(13)?,
        supersedes: row.get(14)?,
        rollout_stage: RolloutStage::parse(&stage_s).map_err(to_err)?,
        rollout_percent: row.get(16)?,
        source_system: row.get(17)?,
        source_pk: row.get(18)?,
        created_at: row.get(19)?,
        updated_at: row.get(20)?,
        schema_version: row.get(21)?,
        ext: Value::Null,
    })
}

/// 审计查询的一行（`rp-registry audit` 的输出单元）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditRow {
    /// audit_event.event_id。
    pub event_id: i64,
    /// 时间戳。
    pub ts: String,
    /// 执行者。
    pub actor: String,
    /// 动作词形。
    pub action: String,
    /// 目标实体 ID。
    pub entity_id: Option<String>,
    /// 明细 JSON 文本。
    pub detail: Option<String>,
    /// 来源系统。
    pub source_system: Option<String>,
}

/// 查询参数（全部可选，CLI flag 一一对应）。
#[derive(Debug, Clone, Default)]
pub struct AuditQuery {
    /// `--kind`：按 detail.kind 过滤。
    pub kind: Option<String>,
    /// `--entry`：按实体 ID 过滤（`<kind>:<key>@<ver>` 或 `tool@ver`）。
    pub entry: Option<String>,
    /// `--action`：按动作词形过滤。
    pub action: Option<String>,
    /// `--actor`：按执行者过滤。
    pub actor: Option<String>,
    /// `--since`：ISO 时间下界（含）。
    pub since: Option<String>,
    /// `--to`：ISO 时间上界（含）。
    pub until: Option<String>,
    /// `--limit`：条数上限。
    pub limit: i64,
    /// `--include-trigger`：是否包含触发器兜底行（缺省不包含，只列应用层行）。
    pub include_trigger: bool,
}

impl AuditQuery {
    /// 缺省查询：最近 200 条应用层行。
    pub fn recent() -> Self {
        Self {
            limit: 200,
            ..Default::default()
        }
    }
}

/// 按时间列出注册面变更（a4 的查询命令）。
pub fn query_audit(conn: &Connection, q: &AuditQuery) -> Result<Vec<AuditRow>, RegistryError> {
    let mut sql = String::from(
        "SELECT event_id, ts, actor, action, entity_id, detail, source_system
           FROM audit_event
          WHERE entity_type = 'registry_entry'",
    );
    if q.since.is_some() {
        sql.push_str(" AND ts >= ?1");
    }
    if q.until.is_some() {
        sql.push_str(" AND ts <= ?2");
    }
    if q.action.is_some() {
        sql.push_str(" AND action = ?3");
    }
    if q.actor.is_some() {
        sql.push_str(" AND actor = ?4");
    }
    if q.entry.is_some() {
        sql.push_str(" AND entity_id = ?5");
    }
    if q.kind.is_some() {
        sql.push_str(" AND json_extract(detail, '$.kind') = ?6");
    }
    if !q.include_trigger {
        sql.push_str(" AND json_extract(detail, '$.source') = 'app'");
    }
    sql.push_str(" ORDER BY ts ASC, event_id ASC LIMIT ?7");

    let limit = if q.limit <= 0 { 200 } else { q.limit };
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        database::rusqlite::params![q.since, q.until, q.action, q.actor, q.entry, q.kind, limit],
        |r| {
            Ok(AuditRow {
                event_id: r.get(0)?,
                ts: r.get(1)?,
                actor: r.get(2)?,
                action: r.get(3)?,
                entity_id: r.get(4)?,
                detail: r.get(5)?,
                source_system: r.get(6)?,
            })
        },
    )?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 触发器兜底行是否真的在（供健康检查/测试断言；不参与写入）。
pub fn count_trigger_rows(conn: &Connection) -> Result<i64, RegistryError> {
    let n = conn.query_row(
        "SELECT count(*) FROM audit_event
          WHERE entity_type = 'registry_entry' AND json_extract(detail, '$.source') = ?1",
        [AUDIT_SOURCE_TRIGGER],
        |r| r.get::<_, i64>(0),
    )?;
    Ok(n)
}
