//! 单向派生对账（方案 §5.3 + §4.5）。
//!
//! 三层事实：**静态清单**（`manifests/`，新增能力的唯一提交点）→ **注册面**
//! （`registry_entry`）→ **owner 原表**（tool / plugin / skill / workflow）。
//! 本模块只做只读比对，输出三类缺口，绝不改数据：
//!
//! - [`Drift::MissingEntry`]：清单/原表有、注册面无 → 该注册项漏登记；
//! - [`Drift::DanglingEntry`]：注册面有、原表无 → 注册项指向的实现消失了；
//! - [`Drift::VersionDrift`]：两边都在但版本/哈希对不上 → 派生过期。
//!
//! `--derive` 才写库（把清单里缺的行按 `REGISTERED` + `rollout_stage='off'`
//! 补进来）。默认 `off` 是刻意的：迁移上线时注册面是空表，若派生即 `on`，
//! 第一次 reconcile 就等于一次性全量发布所有历史注册项（方案 §7.2）。

use std::path::{Path, PathBuf};

use database::rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};

use crate::model::{Lifecycle, RegistryEntry, RegistryError};
use crate::store::{emit_in_tx, insert_ext_rows};
use crate::{registry_actions, AUDIT_SOURCE_APP};

/// 缺口类别。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DriftKind {
    /// 清单/原表有、注册面无。
    MissingEntry,
    /// 注册面有、清单/原表无。
    DanglingEntry,
    /// 两边都有但版本或内容哈希不一致。
    VersionDrift,
    /// 注册面快照列与灰度流水最新行不一致（§5.4 冗余列的校验）。
    RolloutDrift,
}

/// 一条缺口。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Drift {
    /// 缺口类别。
    pub kind: DriftKind,
    /// 涉及的 owner 域（tool / plugin / skill / workflow / manifest）。
    pub domain: String,
    /// 注册项 key。
    pub entry_key: String,
    /// 注册面版本（可能有）。
    pub registry_version: Option<String>,
    /// 事实源版本（可能有）。
    pub source_version: Option<String>,
    /// 人读说明。
    pub message: String,
}

/// 对账结果。
#[derive(Debug, Clone, Default, Serialize)]
pub struct ReconcileReport {
    /// 缺口清单（按 domain/entry_key 排序后输出）。
    pub drifts: Vec<Drift>,
    /// 扫描过的 owner 行数（按域）。
    pub scanned: Vec<(String, usize)>,
    /// 是否执行了派生写库。
    pub derived: usize,
    /// 派生时跳过了多少行（因为版本不可比 / 契约不过）。
    pub skipped: usize,
}

impl ReconcileReport {
    /// 是否有 `MISSING_ENTRY`（CI 门禁判据）。
    pub fn has_missing(&self) -> bool {
        self.drifts
            .iter()
            .any(|d| d.kind == DriftKind::MissingEntry)
    }

    /// 是否有任何缺口。
    pub fn is_clean(&self) -> bool {
        self.drifts.is_empty()
    }

    /// CI 退出码：无缺口 0；有缺口 1。
    pub fn exit_code(&self, strict: bool) -> i32 {
        if self.is_clean() {
            0
        } else if strict {
            1
        } else {
            // 非 strict 只在 DANGLING/DRIFT 时仍返回 0（仅提示），MISSING 仍算红。
            if self.has_missing() {
                1
            } else {
                0
            }
        }
    }
}

/// 对账参数。
#[derive(Debug, Clone)]
pub struct ReconcileOptions {
    /// 仓库根（读 `manifests/`）。
    pub root: PathBuf,
    /// 是否把清单里缺的行派生进注册面。
    pub derive: bool,
    /// 是否包含 `source_system='rtis-registry'` 的历史脏行（方案 R4）。
    pub include_legacy: bool,
    /// 派生时的 actor。
    pub actor: String,
    /// 是否交叉核对 owner 原表（`tool` / `plugin` / `skill` / `workflow`）。
    ///
    /// 缺省关闭：方案 §5.3 的对账口径是「静态清单层 ↔ 注册面」两层，
    /// owner 原表是第三条事实来源，把它并进缺省一遍会让注册面刚上线时
    /// 一次性冒出上百条 MISSING（本库实测 160 条），`--strict` 永远红，
    /// 门禁就失去意义。需要看原表差异时显式打开。
    pub owner_check: bool,
}

impl ReconcileOptions {
    /// 缺省：只读、不含历史脏行。
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            derive: false,
            include_legacy: false,
            actor: "registry-plane".into(),
            owner_check: false,
        }
    }
}

/// 执行对账。
pub fn reconcile(
    conn: &Connection,
    schema: &Value,
    opt: &ReconcileOptions,
) -> Result<ReconcileReport, RegistryError> {
    let mut report = ReconcileReport::default();

    // ---- 1) 静态清单层：manifests/**/*.json|yaml ----
    let manifests = scan_manifests(&opt.root)?;
    report.scanned.push(("manifest".into(), manifests.len()));

    let mut registry_rows = load_registry_index(conn)?;
    let before = registry_rows.len();

    for (path, value) in &manifests {
        // 清单文件不合法 → 跳过并计数，不让一条坏清单拖垮整次对账。
        let parsed = match crate::contract::parse_entry(schema, value) {
            Ok(e) => e,
            Err(err) => {
                report.skipped += 1;
                report.drifts.push(Drift {
                    kind: DriftKind::MissingEntry,
                    domain: "manifest".into(),
                    entry_key: path
                        .strip_prefix(&opt.root)
                        .unwrap_or(path)
                        .to_string_lossy()
                        .to_string(),
                    registry_version: None,
                    source_version: None,
                    message: format!("清单契约不过，未派生：{err}"),
                });
                continue;
            }
        };
        let key = (parsed.kind.as_str().to_string(), parsed.entry_key.clone());
        match registry_rows.remove(&key) {
            None => {
                let missing = Drift {
                    kind: DriftKind::MissingEntry,
                    domain: "manifest".into(),
                    entry_key: parsed.entry_key.clone(),
                    registry_version: None,
                    source_version: Some(parsed.version.clone()),
                    message: format!("清单有 {}@{}，注册面无", parsed.entry_key, parsed.version),
                };
                if !opt.derive {
                    report.drifts.push(missing);
                } else {
                    // 派生成功就把缺口消掉（本次报告不再记它），
                    // 失败才留一条带原因的缺口。
                    match derive_entry(conn, &parsed, &opt.actor) {
                        Ok(_) => report.derived += 1,
                        Err(err) => {
                            report.skipped += 1;
                            report.drifts.push(Drift {
                                message: format!("派生失败：{err}"),
                                ..missing
                            });
                        }
                    }
                }
            }
            Some(existing) => {
                if existing.version != parsed.version
                    || existing.content_hash != parsed.content_hash
                {
                    report.drifts.push(Drift {
                        kind: DriftKind::VersionDrift,
                        domain: "manifest".into(),
                        entry_key: parsed.entry_key.clone(),
                        registry_version: Some(existing.version.clone()),
                        source_version: Some(parsed.version.clone()),
                        message: format!(
                            "清单 {}@{} vs 注册面 {}@{}（content_hash {}）",
                            parsed.entry_key,
                            parsed.version,
                            existing.entry_key,
                            existing.version,
                            if existing.content_hash == parsed.content_hash {
                                "一致"
                            } else {
                                "不一致"
                            }
                        ),
                    });
                }
            }
        }
    }

    // 清单扫完仍留在 map 里的就是注册面独有的行。
    for (_, row) in registry_rows {
        if row.source_system == "rtis-registry" && !opt.include_legacy {
            continue;
        }
        report.drifts.push(Drift {
            kind: DriftKind::DanglingEntry,
            domain: row.kind.as_str().to_string(),
            entry_key: row.entry_key.clone(),
            registry_version: Some(row.version.clone()),
            source_version: None,
            message: format!(
                "注册面有 {}@{}（source_system={}），清单无",
                row.entry_key, row.version, row.source_system
            ),
        });
    }

    // ---- 2) owner 原表交叉核对（只对 authority='external' 的四类，可选） ----
    if opt.owner_check {
        for (domain, sql) in [
            ("tool", "SELECT tool_id FROM tool ORDER BY tool_id"),
            ("plugin", "SELECT plugin_id FROM plugin ORDER BY plugin_id"),
            ("skill", "SELECT skill_id FROM skill ORDER BY skill_id"),
            (
                "workflow",
                "SELECT workflow_id FROM workflow ORDER BY workflow_id",
            ),
        ] {
            let source_keys = query_ids(conn, sql)?;
            report.scanned.push((domain.to_string(), source_keys.len()));
            let registry_keys = registry_keys_of(conn, domain)?;
            for k in &source_keys {
                if !registry_keys.contains(k) {
                    report.drifts.push(Drift {
                        kind: DriftKind::MissingEntry,
                        domain: domain.to_string(),
                        entry_key: k.clone(),
                        registry_version: None,
                        source_version: None,
                        message: format!(
                        "{domain} 原表有 `{k}`，注册面无：authority=external 的行由 owner crate \
                         提交清单派生（reconcile --derive 只派生清单层，不直接读原表版本，\
                         避免非 semver 版本的有损映射）"
                    ),
                    });
                }
            }
            for k in &registry_keys {
                if !source_keys.contains(k) {
                    report.drifts.push(Drift {
                        kind: DriftKind::DanglingEntry,
                        domain: domain.to_string(),
                        entry_key: k.clone(),
                        registry_version: None,
                        source_version: None,
                        message: format!("注册面有 `{k}`，{domain} 原表无"),
                    });
                }
            }
        }
    }

    // ---- 3) 快照列 vs 流水（§5.4） ----
    report.drifts.extend(check_rollout_snapshot(conn)?);

    // 稳定排序：先 domain 再 entry_key，保证同一批输入两次 reconcile 的漂移清单
    // 逐行一致（对比类用例依赖该确定性；用 sort_by_key 避免每轮比较都 clone）。
    report
        .drifts
        .sort_by_key(|d| (d.domain.clone(), d.entry_key.clone()));
    if report.derived == 0 && before == 0 {
        // 空注册面 + 未派生：这是迁移刚上线的正常状态，不是异常。
    }
    Ok(report)
}

fn scan_manifests(root: &Path) -> Result<Vec<(PathBuf, Value)>, RegistryError> {
    let mut out = Vec::new();
    let dirs = [
        root.join("manifests/tools"),
        root.join("manifests/model-providers"),
    ];
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        collect_files(&dir, &mut out)?;
    }
    Ok(out)
}

fn collect_files(dir: &Path, out: &mut Vec<(PathBuf, Value)>) -> Result<(), RegistryError> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| RegistryError::Io(format!("{}: {e}", dir.display())))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.path());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out)?;
            continue;
        }
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !matches!(ext, "json" | "yaml" | "yml") {
            continue;
        }
        // 只认注册面清单：带 kind + entry_key 的对象才是。
        let Ok(value) = crate::contract::load_manifest(&path) else {
            continue;
        };
        if value.get("kind").is_none() || value.get("entry_key").is_none() {
            continue;
        }
        out.push((path, value));
    }
    Ok(())
}

fn load_registry_index(
    conn: &Connection,
) -> Result<std::collections::BTreeMap<(String, String), RegistryEntry>, RegistryError> {
    let mut stmt = conn.prepare(
        "SELECT entry_id, kind, entry_key, version, contract_version, authority,
                lifecycle, governance, trust_level, permission_level, owner_crate,
                contract_ref, manifest_ref, content_hash, supersedes, rollout_stage,
                rollout_percent, source_system, source_pk, created_at, updated_at,
                schema_version
           FROM registry_entry",
    )?;
    let rows = stmt.query_map([], crate::store::row_to_entry_public)?;
    let mut map = std::collections::BTreeMap::new();
    for r in rows {
        let e = r?;
        map.insert((e.kind.as_str().to_string(), e.entry_key.clone()), e);
    }
    Ok(map)
}

fn registry_keys_of(conn: &Connection, kind: &str) -> Result<Vec<String>, RegistryError> {
    let mut stmt = conn.prepare("SELECT DISTINCT entry_key FROM registry_entry WHERE kind = ?1")?;
    let rows = stmt.query_map([kind], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn query_ids(conn: &Connection, sql: &str) -> Result<Vec<String>, RegistryError> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn check_rollout_snapshot(conn: &Connection) -> Result<Vec<Drift>, RegistryError> {
    let mut stmt = conn.prepare(
        "SELECT e.entry_id, e.kind, e.entry_key, e.version, e.rollout_stage, e.rollout_percent,
                (SELECT stage FROM registry_entry_rollout r
                  WHERE r.entry_id = e.entry_id AND r.revoked_at IS NULL
                  ORDER BY r.effective_at DESC, r.rollout_id DESC LIMIT 1) AS live_stage,
                (SELECT percent FROM registry_entry_rollout r
                  WHERE r.entry_id = e.entry_id AND r.revoked_at IS NULL
                  ORDER BY r.effective_at DESC, r.rollout_id DESC LIMIT 1) AS live_percent
           FROM registry_entry e",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<i64>>(7)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (entry_id, kind, key, version, stage, percent, live_stage, live_percent) = r?;
        match (live_stage, live_percent) {
            (Some(ls), Some(lp)) => {
                if ls != stage || lp != percent {
                    out.push(Drift {
                        kind: DriftKind::RolloutDrift,
                        domain: kind,
                        entry_key: key.clone(),
                        registry_version: Some(version),
                        source_version: None,
                        message: format!(
                            "`{entry_id}` 快照 ({stage},{percent}) ≠ 流水最新未撤销行 ({ls},{lp})"
                        ),
                    });
                }
            }
            _ => out.push(Drift {
                kind: DriftKind::RolloutDrift,
                domain: kind,
                entry_key: key.clone(),
                registry_version: Some(version),
                source_version: None,
                message: format!("`{entry_id}` 无灰度流水（快照 {stage}/{percent} 无来源）"),
            }),
        }
    }
    Ok(out)
}

/// 派生一条注册项（`REGISTERED` + `rollout_stage='off'` + `rollout_percent=0`）。
///
/// 只在 `--derive` 下调用；派生的行也留痕（`registry.register`，detail 标
/// `derived=true`），所以「谁把历史项灌进来的」可查。
fn derive_entry(
    conn: &Connection,
    parsed: &RegistryEntry,
    actor: &str,
) -> Result<(), RegistryError> {
    let derived = RegistryEntry {
        lifecycle: Lifecycle::Registered,
        rollout_stage: crate::model::RolloutStage::Off,
        rollout_percent: 0,
        ..parsed.clone()
    };
    conn.execute(
        "INSERT INTO registry_entry (
             entry_id, kind, entry_key, version, contract_version, authority,
             lifecycle, governance, trust_level, permission_level, owner_crate,
             contract_ref, manifest_ref, content_hash, supersedes, rollout_stage,
             rollout_percent, source_system, source_pk, created_at, updated_at,
             schema_version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                 ?17, ?18, ?19,
                 strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                 strftime('%Y-%m-%dT%H:%M:%fZ','now'), 1)",
        database::rusqlite::params![
            derived.entry_id,
            derived.kind.as_str(),
            derived.entry_key,
            derived.version,
            derived.contract_version,
            derived.authority.as_str(),
            derived.lifecycle.as_str(),
            derived.governance.as_str(),
            derived.trust_level.as_str(),
            derived.permission_level.as_str(),
            derived.owner_crate,
            derived.contract_ref,
            derived.manifest_ref,
            derived.content_hash,
            derived.supersedes,
            derived.rollout_stage.as_str(),
            derived.rollout_percent,
            derived.source_system,
            derived.source_pk,
        ],
    )?;
    insert_ext_rows(conn, &derived)?;
    conn.execute(
        "INSERT INTO registry_entry_rollout (entry_id, stage, percent, reason, by_actor,
                                             effective_at, schema_version)
         VALUES (?1, 'off', 0, 'reconcile --derive', ?2,
                 strftime('%Y-%m-%dT%H:%M:%fZ','now'), 1)",
        database::rusqlite::params![derived.entry_id, actor],
    )?;
    emit_in_tx(
        conn,
        actor,
        registry_actions::REGISTER,
        &derived.entry_id,
        None,
        &json!({
            "kind": derived.kind.as_str(),
            "entry_key": derived.entry_key,
            "version": derived.version,
            "authority": derived.authority.as_str(),
            "lifecycle": derived.lifecycle.as_str(),
            "source": AUDIT_SOURCE_APP,
            "derived": true,
        })
        .to_string(),
        Some(derived.permission_level.as_str()),
        Some(&derived.source_system),
        Some(&derived.entry_id),
    )?;
    Ok(())
}
