//! 注册契约校验门面（方案 §3.1）。
//!
//! `schemas/registry-entry/v1.json` 是九类注册项的**结构**契约：公共字段必填、
//! 枚举、`entry_key`/`version` pattern、九类 `ext` 白名单（`allOf` 与 `if/then`
//! 分支）。本模块把它接进写入路径，让「提交注册项」的第一步就是契约测试
//! （a3 的「提交注册项 + 契约测试通过」）。
//!
//! 语义一致性（版本严格递增、ext 与 kind 匹配的后置判定、owner 表派生
//! 一致）不在本模块。schema 只承诺结构合法，语义由 [`crate::store`] 与
//! [`crate::reconcile`] 在写入路径上校验。
//!
//! 契约版本：v1（`schemas/registry-entry/v1.json` 与本节同版本号演进）。

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::model::{RegistryEntry, RegistryError};

/// 契约文件在仓库内的相对路径。
pub const CONTRACT_REL_PATH: &str = "schemas/registry-entry/v1.json";

/// 仓库根锚：`RP_REPO_ROOT` 优先，缺省 `CARGO_MANIFEST_DIR/../..`
/// （与 `crates/database/src/bin/rp-admin.rs:909` 同惯例，使 CLI 不依赖 cwd）。
pub fn repo_root() -> PathBuf {
    if let Ok(root) = std::env::var("RP_REPO_ROOT") {
        if !root.trim().is_empty() {
            return PathBuf::from(root);
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 载入注册契约 schema（`schemas/registry-entry/v1.json`）。
pub fn load_contract(root: &Path) -> Result<Value, RegistryError> {
    let path = root.join(CONTRACT_REL_PATH);
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| RegistryError::Io(format!("{}: {e}", path.display())))?;
    serde_json::from_str(&raw)
        .map_err(|e| RegistryError::Contract(format!("{} 不是合法 JSON: {e}", path.display())))
}

/// 契约文件本身是否是合法的 draft 2020-12 JSON Schema 文档。
pub fn check_contract_document(schema: &Value) -> Result<(), RegistryError> {
    let meta = jsonschema::meta::validator_for(schema)
        .map_err(|e| RegistryError::Contract(format!("contract 不是合法 JSON Schema: {e}")))?;
    meta.validate(schema)
        .map_err(|e| RegistryError::Contract(format!("contract 结构非法: {e}")))
}

/// 用任意 draft 2020-12 契约校验一个实例。
///
/// 两份对外契约（MCP Gateway / Connector Hub）与注册契约共用这一条路径，
/// 保证「契约校验」在仓里只有一种实现。
pub fn validate_instance(schema: &Value, instance: &Value) -> Result<(), RegistryError> {
    let validator = jsonschema::validator_for(schema)
        .map_err(|e| RegistryError::Contract(format!("contract 编译失败: {e}")))?;
    validator
        .validate(instance)
        .map_err(|e| RegistryError::Contract(format!("不满足契约: {e}")))
}

/// 用注册契约校验一条注册项（结构层）。
pub fn validate_entry(schema: &Value, entry: &Value) -> Result<(), RegistryError> {
    validate_instance(schema, entry)
}

/// 校验并解析成 [`RegistryEntry`]（结构 + 枚举 + `content_hash` 可复算）。
///
/// `content_hash` 复算是 a3 的机器判据之一：manifest 里写的哈希必须等于
/// 去掉该字段后规范化 JSON 的 sha256，杜绝「手填一个哈希就过」。
pub fn parse_entry(schema: &Value, manifest: &Value) -> Result<RegistryEntry, RegistryError> {
    validate_entry(schema, manifest)?;
    let declared = manifest
        .get("content_hash")
        .and_then(Value::as_str)
        .ok_or_else(|| RegistryError::Contract("missing `content_hash`".into()))?;
    let computed = RegistryEntry::recompute_content_hash(manifest);
    if declared != computed {
        return Err(RegistryError::Contract(format!(
            "content_hash 不可复算：manifest 写 {declared}，规范化 JSON 实算 {computed}"
        )));
    }
    RegistryEntry::from_manifest(manifest)
}

/// 从文件载入注册项（支持 JSON 与 YAML：JSON 是 YAML 1.2 子集，与
/// `rp-tool --manifest` 同口径）。
pub fn load_manifest(path: &Path) -> Result<Value, RegistryError> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| RegistryError::Io(format!("{}: {e}", path.display())))?;
    let value: Value = serde_yaml_ng::from_str(&raw)
        .map_err(|e| RegistryError::Contract(format!("{} 解析失败: {e}", path.display())))?;
    if !value.is_object() {
        return Err(RegistryError::Contract(format!(
            "{} 顶层必须是映射/对象",
            path.display()
        )));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        repo_root()
    }

    #[test]
    fn contract_document_is_valid() {
        let schema = load_contract(&root()).expect("contract 可载入");
        check_contract_document(&schema).expect("contract 是合法 JSON Schema");
    }

    #[test]
    fn sample_model_provider_passes_and_hash_recomputes() {
        let schema = load_contract(&root()).unwrap();
        let man = load_manifest(&root().join("manifests/model-providers/openai.compatible.json"))
            .unwrap();
        let e = parse_entry(&schema, &man).expect("样例应通过契约与哈希复算");
        assert_eq!(e.entry_key, "openai.compatible");
        assert_eq!(e.kind.as_str(), "model_provider");
    }

    #[test]
    fn tampered_hash_rejected() {
        let schema = load_contract(&root()).unwrap();
        let mut man =
            load_manifest(&root().join("manifests/model-providers/openai.compatible.json"))
                .unwrap();
        man["content_hash"] = Value::String("0".repeat(64));
        let err = parse_entry(&schema, &man).unwrap_err();
        assert!(
            matches!(err, RegistryError::Contract(_)),
            "应报契约错：{err}"
        );
    }

    #[test]
    fn ext_isolation_rejects_parser_fields_on_tool() {
        let schema = load_contract(&root()).unwrap();
        let inst = serde_json::json!({
            "schema_version": "1", "kind": "tool", "entry_key": "rip.doc.parse",
            "version": "1.0.0", "contract_version": "1.0.0", "authority": "external",
            "lifecycle": "ENABLED", "governance": "ACTIVE", "trust_level": "official",
            "permission_level": "T0", "owner_crate": "tool-registry",
            "contract_ref": "x", "content_hash": "b".repeat(64),
            "rollout_stage": "on", "rollout_percent": 100, "source_system": "registry-plane",
            "ext": {"input_formats": [".pdf"]}
        });
        let err = validate_entry(&schema, &inst).unwrap_err();
        assert!(matches!(err, RegistryError::Contract(_)));
    }

    #[test]
    fn bad_entry_key_pattern_rejected() {
        let schema = load_contract(&root()).unwrap();
        let inst = serde_json::json!({
            "schema_version": "1", "kind": "model_provider", "entry_key": "Bad.Name",
            "version": "1.0.0", "contract_version": "1.0.0", "authority": "registry_entry",
            "lifecycle": "ENABLED", "governance": "ACTIVE", "trust_level": "official",
            "permission_level": "T0", "owner_crate": "agent-engine",
            "contract_ref": "x", "content_hash": "b".repeat(64),
            "rollout_stage": "on", "rollout_percent": 100, "source_system": "registry-plane",
            "ext": {"api_style": "openai-compatible", "models": ["m"]}
        });
        assert!(
            validate_entry(&schema, &inst).is_err(),
            "大写 entry_key 应被拒"
        );
    }
}
