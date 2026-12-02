//! Upper-level plugin orchestration.
//!
//! STIX parsing runs through the registered Tool Manifest and Tool Engine
//! Worker Protocol. Plugin Runtime remains unaware of tool execution.

use std::path::{Component, Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use database::Pool;
use domain::ToolRunStatus;
use serde_json::{json, Value};
use tool_engine::adapter::{
    execute_via_engine, AdapterCall, PythonWorkerAdapter, PythonWorkerConfig, RestartPolicy,
};
use tool_engine::venv::VenvConfig;
use tool_engine::Engine;
use tool_registry::Registry;

const STIX_TOOL_ID: &str = "rip.knowledge.stix.decode";
const STIX_TOOL_MANIFEST: &str =
    include_str!("../../../manifests/tools/rip.knowledge.stix.decode.json");
const STIX_SOURCE_FILENAME: &str = "enterprise-attack.json";
const MAX_STIX_SOURCE_BYTES: u64 = 256 * 1024 * 1024;
static NEXT_RUN_ID: AtomicU64 = AtomicU64::new(1);

fn runtime_error(code: &str, message: impl Into<String>) -> plugin_runtime::RuntimeError {
    plugin_runtime::RuntimeError {
        code: code.to_string(),
        message: message.into(),
        details: None,
    }
}

fn stix_tool_manifest() -> Result<Value, plugin_runtime::RuntimeError> {
    serde_json::from_str(STIX_TOOL_MANIFEST)
        .map_err(|error| runtime_error("stix_tool_manifest_invalid", error.to_string()))
}

/// Register the repository-owned decoder Manifest once, without silently
/// replacing a different current tool version.
pub fn register_stix_decoder_tool(pool: &Pool) -> Result<(), plugin_runtime::RuntimeError> {
    let manifest = stix_tool_manifest()?;
    let registry = Registry::open(pool.clone());
    match registry.query(STIX_TOOL_ID) {
        Ok(detail) => {
            let expected_hash = tool_registry::content_hash(&manifest);
            let current = detail
                .versions
                .iter()
                .find(|version| version.status == "current");
            if detail.current_version.as_deref() == manifest["version"].as_str()
                && current.is_some_and(|version| version.content_hash == expected_hash)
            {
                return Ok(());
            }
            // Explicit repository-owned upgrade path. The 0.1.2 release adds
            // ATT&CK Campaign and Detection Strategy graph identities; unknown
            // version jumps and same-version content drift remain fail-closed.
            let current_version = detail.current_version.as_deref();
            let next_version = manifest["version"].as_str();
            let approved_upgrade = matches!(
                (current_version, next_version),
                (Some("0.1.0"), Some("0.1.1" | "0.1.2")) | (Some("0.1.1"), Some("0.1.2"))
            );
            if approved_upgrade {
                return registry.register(&manifest).map(|_| ()).map_err(|error| {
                    runtime_error("stix_tool_registration_upgrade_failed", error.to_string())
                });
            }
            Err(runtime_error(
                "stix_tool_registration_mismatch",
                "the registered STIX decoder differs from the repository Manifest; refusing an unrecognized upgrade",
            ))
        }
        Err(tool_registry::RegistryError::NotFound { .. }) => registry
            .register(&manifest)
            .map(|_| ())
            .map_err(|error| runtime_error("stix_tool_registration_failed", error.to_string())),
        Err(error) => Err(runtime_error(
            "stix_tool_registry_unavailable",
            error.to_string(),
        )),
    }
}

fn require_stix_decoder_tool(registry: &Registry) -> Result<Value, plugin_runtime::RuntimeError> {
    let manifest = stix_tool_manifest()?;
    let expected_hash = tool_registry::content_hash(&manifest);
    let detail = registry.query(STIX_TOOL_ID).map_err(|error| {
        runtime_error(
            "stix_tool_not_registered",
            format!(
                "register manifests/tools/rip.knowledge.stix.decode.json before ATT&CK ingestion: {error}"
            ),
        )
    })?;
    let current = detail
        .versions
        .iter()
        .find(|version| version.status == "current");
    if detail.current_version.as_deref() != manifest["version"].as_str()
        || !current.is_some_and(|version| version.content_hash == expected_hash)
    {
        return Err(runtime_error(
            "stix_tool_registration_mismatch",
            "the current STIX decoder ToolRun does not match the repository Manifest",
        ));
    }
    Ok(manifest)
}

fn declared_stix_source_path(
    plugin_manifest: &Value,
) -> Result<Option<&str>, plugin_runtime::RuntimeError> {
    let capabilities = plugin_manifest
        .get("capabilities")
        .and_then(Value::as_array)
        .ok_or_else(|| runtime_error("manifest_invalid", "capabilities must be an array"))?;
    for capability in capabilities {
        if capability.get("type").and_then(Value::as_str) != Some("knowledge_source") {
            continue;
        }
        let Some(kinds) = capability
            .pointer("/provides/kinds")
            .and_then(Value::as_object)
        else {
            continue;
        };
        let Some(catalog) = kinds.get("catalog_entry").and_then(Value::as_object) else {
            continue;
        };
        if catalog.get("parser").and_then(Value::as_str) == Some("attack_stix_json") {
            let path = catalog
                .get("source_path")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    runtime_error(
                        "manifest_invalid",
                        "attack_stix_json requires catalog_entry.source_path",
                    )
                })?;
            return Ok(Some(path));
        }
    }
    Ok(None)
}

fn validate_source_file(
    plugin_manifest: &Value,
    package_dir: &Path,
) -> Result<(PathBuf, String), plugin_runtime::RuntimeError> {
    let source_path = declared_stix_source_path(plugin_manifest)?.ok_or_else(|| {
        runtime_error(
            "stix_decoder_not_required",
            "plugin does not declare the attack_stix_json parser",
        )
    })?;
    let relative_path = Path::new(source_path);
    if source_path != STIX_SOURCE_FILENAME
        || relative_path.is_absolute()
        || relative_path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(runtime_error(
            "stix_source_path_unsupported",
            "the STIX decoder accepts only enterprise-attack.json at the package root",
        ));
    }
    let package_root = package_dir.canonicalize().map_err(|error| {
        runtime_error(
            "stix_package_unavailable",
            format!("resolve pinned package directory: {error}"),
        )
    })?;
    if !package_root.is_dir() {
        return Err(runtime_error(
            "stix_package_unavailable",
            "pinned package path must be a directory",
        ));
    }
    let source_file = package_root.join(relative_path);
    let resolved_file = source_file.canonicalize().map_err(|error| {
        runtime_error(
            "stix_source_unavailable",
            format!("resolve pinned ATT&CK bundle: {error}"),
        )
    })?;
    if !resolved_file.starts_with(&package_root) || !resolved_file.is_file() {
        return Err(runtime_error(
            "stix_source_path_invalid",
            "ATT&CK bundle must be a regular file inside the pinned package",
        ));
    }
    let size = resolved_file
        .metadata()
        .map_err(|error| runtime_error("stix_source_stat_failed", error.to_string()))?
        .len();
    if size == 0 || size > MAX_STIX_SOURCE_BYTES {
        return Err(runtime_error(
            "stix_source_size_invalid",
            format!("ATT&CK STIX source size {size} exceeds the 256 MiB limit"),
        ));
    }
    Ok((package_root, source_path.to_string()))
}

fn run_stix_decoder_tool(
    pool: &Pool,
    plugin_manifest: &Value,
    package_dir: &Path,
) -> Result<plugin_runtime::StixDecodedBundle, plugin_runtime::RuntimeError> {
    plugin_runtime::validate_stix_source_rights(pool, plugin_manifest)?;
    let (package_root, _) = validate_source_file(plugin_manifest, package_dir)?;
    register_stix_decoder_tool(pool)?;
    let registry = Registry::open(pool.clone());
    let tool_manifest = require_stix_decoder_tool(&registry)?;
    let runtime = &tool_manifest["runtime"];
    let command = runtime["command"]
        .as_array()
        .ok_or_else(|| runtime_error("stix_tool_manifest_invalid", "runtime.command missing"))?
        .iter()
        .map(|arg| {
            arg.as_str().map(str::to_string).ok_or_else(|| {
                runtime_error(
                    "stix_tool_manifest_invalid",
                    "runtime.command must contain only strings",
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if command.is_empty() {
        return Err(runtime_error(
            "stix_tool_manifest_invalid",
            "runtime.command must not be empty",
        ));
    }
    let working_dir = repo_root().canonicalize().map_err(|error| {
        runtime_error(
            "stix_tool_working_dir_invalid",
            format!("resolve repository root: {error}"),
        )
    })?;
    let venv_config = runtime
        .get("venv")
        .cloned()
        .map(serde_json::from_value::<VenvConfig>)
        .transpose()
        .map_err(|error| {
            runtime_error(
                "stix_tool_manifest_invalid",
                format!("runtime.venv: {error}"),
            )
        })?;
    let adapter = PythonWorkerAdapter::new(PythonWorkerConfig {
        worker_name: runtime["worker_name"]
            .as_str()
            .ok_or_else(|| {
                runtime_error("stix_tool_manifest_invalid", "runtime.worker_name missing")
            })?
            .to_string(),
        command,
        working_dir: Some(working_dir),
        restart: match runtime["restart"].as_str() {
            Some("per_run") => RestartPolicy::PerRun,
            Some("pooled") => RestartPolicy::Pooled,
            _ => {
                return Err(runtime_error(
                    "stix_tool_manifest_invalid",
                    "runtime.restart must be per_run or pooled",
                ));
            }
        },
        inherit_environment: false,
        extra_env: vec![(
            "STIX_PACKAGE_ROOT".to_string(),
            package_root.to_string_lossy().into_owned(),
        )],
        handshake_timeout: Duration::from_secs(10),
        venv_config,
        venv_identity: None,
    });
    let engine = Engine::open(pool.clone(), registry);
    let run_id = format!(
        "rn-stix-{}-{}",
        process::id(),
        NEXT_RUN_ID.fetch_add(1, Ordering::Relaxed)
    );
    let timeout_seconds = tool_manifest["resources"]["timeout_seconds"]
        .as_u64()
        .ok_or_else(|| {
            runtime_error(
                "stix_tool_manifest_invalid",
                "resources.timeout_seconds missing",
            )
        })?;
    let max_output_bytes = tool_manifest["resources"]["max_output_bytes"]
        .as_u64()
        .ok_or_else(|| {
            runtime_error(
                "stix_tool_manifest_invalid",
                "resources.max_output_bytes missing",
            )
        })?;
    let submitted = engine
        .submit(&json!({
            "protocol_version": "1",
            "tool_id": STIX_TOOL_ID,
            "tool_version": tool_manifest["version"],
            "run_id": run_id,
            "input": {},
            "workspace_id": "ws-default",
            "budget": {
                "timeout_seconds": timeout_seconds,
                "max_output_bytes": max_output_bytes
            }
        }))
        .map_err(|error| runtime_error("stix_tool_run_rejected", error.to_string()))?;
    let outcome = execute_via_engine(AdapterCall {
        engine: &engine,
        run_id: &submitted.run_id,
        adapter: &adapter,
        cancel_after: None,
    })
    .map_err(|error| runtime_error("stix_tool_run_failed", error.to_string()))?;
    if outcome.envelope.status != ToolRunStatus::Succeeded {
        let failure = outcome
            .envelope
            .error
            .map(|error| format!("{}: {}", error.code, error.message))
            .unwrap_or_else(|| "ToolRun returned a non-success status".to_string());
        return Err(runtime_error("stix_tool_run_failed", failure));
    }
    let result = outcome.envelope.result.ok_or_else(|| {
        runtime_error(
            "stix_tool_result_invalid",
            "successful STIX ToolRun did not return a result",
        )
    })?;
    let source_sha256 = result["source_sha256"]
        .as_str()
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| {
            runtime_error(
                "stix_tool_result_invalid",
                "STIX ToolRun returned an invalid source SHA-256",
            )
        })?
        .to_ascii_lowercase();
    let source_bytes = result["source_bytes"].as_u64().ok_or_else(|| {
        runtime_error(
            "stix_tool_result_invalid",
            "STIX ToolRun returned an invalid source byte count",
        )
    })?;
    let objects = result["objects"].as_array().cloned().ok_or_else(|| {
        runtime_error(
            "stix_tool_result_invalid",
            "STIX ToolRun returned no object array",
        )
    })?;
    let graph_objects = result["graph_objects"].as_array().cloned().ok_or_else(|| {
        runtime_error(
            "stix_tool_result_invalid",
            "STIX ToolRun returned no metadata-only graph object array",
        )
    })?;
    Ok(plugin_runtime::StixDecodedBundle {
        source_sha256,
        source_bytes,
        objects,
        graph_objects,
    })
}

const STIX_INTEROP_TOOL_ID: &str = "rip.knowledge.stix.interop";
const STIX_INTEROP_TOOL_MANIFEST: &str =
    include_str!("../../../manifests/tools/rip.knowledge.stix.interop.json");

fn stix_interop_tool_manifest() -> Result<Value, plugin_runtime::RuntimeError> {
    serde_json::from_str(STIX_INTEROP_TOOL_MANIFEST)
        .map_err(|error| runtime_error("stix_interop_manifest_invalid", error.to_string()))
}

/// Register the repository-owned generic STIX 2.1 interoperability worker.
pub fn register_stix_interop_tool(pool: &Pool) -> Result<(), plugin_runtime::RuntimeError> {
    let manifest = stix_interop_tool_manifest()?;
    let registry = Registry::open(pool.clone());
    match registry.query(STIX_INTEROP_TOOL_ID) {
        Ok(detail) => {
            let expected_hash = tool_registry::content_hash(&manifest);
            let current = detail
                .versions
                .iter()
                .find(|version| version.status == "current");
            if detail.current_version.as_deref() == manifest["version"].as_str()
                && current.is_some_and(|version| version.content_hash == expected_hash)
            {
                Ok(())
            } else {
                Err(runtime_error(
                    "stix_interop_registration_mismatch",
                    "the registered STIX interoperability worker differs from the repository Manifest",
                ))
            }
        }
        Err(tool_registry::RegistryError::NotFound { .. }) => registry
            .register(&manifest)
            .map(|_| ())
            .map_err(|error| runtime_error("stix_interop_registration_failed", error.to_string())),
        Err(error) => Err(runtime_error(
            "stix_interop_registry_unavailable",
            error.to_string(),
        )),
    }
}

/// Run a generic STIX 2.1 import/export operation through a real ToolRun.
///
/// The worker validates and converts data only; it never writes the knowledge
/// graph. Import rights, entity mapping, Evidence attachment and relation review
/// remain separate governance steps.
pub fn run_stix_interop_tool(
    pool: &Pool,
    input: &Value,
) -> Result<Value, plugin_runtime::RuntimeError> {
    let operation = input
        .get("op")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "import" | "export"))
        .ok_or_else(|| {
            runtime_error("stix_interop_input_invalid", "op must be import or export")
        })?;
    register_stix_interop_tool(pool)?;
    let manifest = stix_interop_tool_manifest()?;
    let registry = Registry::open(pool.clone());
    let detail = registry
        .query(STIX_INTEROP_TOOL_ID)
        .map_err(|error| runtime_error("stix_interop_tool_not_registered", error.to_string()))?;
    let expected_hash = tool_registry::content_hash(&manifest);
    let current = detail
        .versions
        .iter()
        .find(|version| version.status == "current");
    if detail.current_version.as_deref() != manifest["version"].as_str()
        || !current.is_some_and(|version| version.content_hash == expected_hash)
    {
        return Err(runtime_error(
            "stix_interop_registration_mismatch",
            "the current STIX interoperability ToolRun does not match the repository Manifest",
        ));
    }

    let runtime = &manifest["runtime"];
    let command = runtime["command"]
        .as_array()
        .ok_or_else(|| runtime_error("stix_interop_manifest_invalid", "runtime.command missing"))?
        .iter()
        .map(|arg| {
            arg.as_str().map(str::to_string).ok_or_else(|| {
                runtime_error(
                    "stix_interop_manifest_invalid",
                    "runtime.command must contain strings",
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if command.is_empty() {
        return Err(runtime_error(
            "stix_interop_manifest_invalid",
            "runtime.command must not be empty",
        ));
    }
    let working_dir = repo_root()
        .canonicalize()
        .map_err(|error| runtime_error("stix_interop_working_dir_invalid", error.to_string()))?;
    let venv_config = runtime
        .get("venv")
        .cloned()
        .map(serde_json::from_value::<VenvConfig>)
        .transpose()
        .map_err(|error| runtime_error("stix_interop_manifest_invalid", error.to_string()))?;
    let adapter = PythonWorkerAdapter::new(PythonWorkerConfig {
        worker_name: runtime["worker_name"]
            .as_str()
            .ok_or_else(|| runtime_error("stix_interop_manifest_invalid", "worker_name missing"))?
            .to_string(),
        command,
        working_dir: Some(working_dir),
        restart: match runtime["restart"].as_str() {
            Some("per_run") => RestartPolicy::PerRun,
            Some("pooled") => RestartPolicy::Pooled,
            _ => {
                return Err(runtime_error(
                    "stix_interop_manifest_invalid",
                    "runtime.restart must be per_run or pooled",
                ));
            }
        },
        inherit_environment: false,
        extra_env: Vec::new(),
        handshake_timeout: Duration::from_secs(10),
        venv_config,
        venv_identity: None,
    });
    let engine = Engine::open(pool.clone(), registry);
    let run_id = format!(
        "rn-stix-interop-{}-{}",
        process::id(),
        NEXT_RUN_ID.fetch_add(1, Ordering::Relaxed)
    );
    let timeout_seconds = manifest["resources"]["timeout_seconds"]
        .as_u64()
        .ok_or_else(|| runtime_error("stix_interop_manifest_invalid", "timeout_seconds missing"))?;
    let max_output_bytes = manifest["resources"]["max_output_bytes"]
        .as_u64()
        .ok_or_else(|| {
            runtime_error("stix_interop_manifest_invalid", "max_output_bytes missing")
        })?;
    let submitted = engine
        .submit(&json!({
            "protocol_version": "1",
            "tool_id": STIX_INTEROP_TOOL_ID,
            "tool_version": manifest["version"],
            "run_id": run_id,
            "input": input,
            "workspace_id": "ws-default",
            "budget": {
                "timeout_seconds": timeout_seconds,
                "max_output_bytes": max_output_bytes
            }
        }))
        .map_err(|error| runtime_error("stix_interop_toolrun_rejected", error.to_string()))?;
    let outcome = execute_via_engine(AdapterCall {
        engine: &engine,
        run_id: &submitted.run_id,
        adapter: &adapter,
        cancel_after: None,
    })
    .map_err(|error| runtime_error("stix_interop_toolrun_failed", error.to_string()))?;
    if outcome.envelope.status != ToolRunStatus::Succeeded {
        let failure = outcome
            .envelope
            .error
            .map(|error| format!("{}: {}", error.code, error.message))
            .unwrap_or_else(|| {
                "STIX interoperability ToolRun returned a non-success status".to_string()
            });
        return Err(runtime_error("stix_interop_toolrun_failed", failure));
    }
    outcome.envelope.result.ok_or_else(|| {
        runtime_error(
            "stix_interop_result_invalid",
            format!("successful {operation} ToolRun did not return a result"),
        )
    })
}

fn is_stix_manifest(manifest: &Value) -> Result<bool, plugin_runtime::RuntimeError> {
    Ok(declared_stix_source_path(manifest)?.is_some())
}

/// Ingest a source; ATT&CK STIX first passes source-rights review and then the
/// same registered ToolRun decoder used by source synchronization.
pub fn ingest_knowledge_source(
    pool: &Pool,
    manifest: &Value,
    package_dir: &Path,
    options: &plugin_runtime::IngestOptions,
) -> Result<plugin_runtime::IngestReport, plugin_runtime::RuntimeError> {
    let mut options = options.clone();
    options.attack_stix_bundle = if is_stix_manifest(manifest)? {
        plugin_runtime::validate_stix_source_rights(pool, manifest)?;
        Some(run_stix_decoder_tool(pool, manifest, package_dir)?)
    } else {
        None
    };
    plugin_runtime::ingest_knowledge_source_with_opts(pool, manifest, package_dir, &options)
}

/// Sync a source through Plugin Runtime, injecting only the upper-level
/// Tool Engine decoder for STIX sources.
pub fn sync_knowledge_source(
    pool: &Pool,
    manifest: &Value,
    package_dir: &Path,
    options: &plugin_runtime::SyncOptions,
) -> Result<plugin_runtime::SyncReport, plugin_runtime::RuntimeError> {
    // The Plugin Runtime decoder callback is stored behind a trait object whose
    // lifetime is independent of this stack frame. Own a cheap Pool clone in the
    // closure instead of capturing the borrowed `pool` reference.
    let decoder_pool = pool.clone();
    let decode = move |manifest: &Value,
                       package_dir: &Path|
          -> Result<
        plugin_runtime::StixDecodedBundle,
        plugin_runtime::RuntimeError,
    > { run_stix_decoder_tool(&decoder_pool, manifest, package_dir) };
    plugin_runtime::sync_knowledge_source_with_stix_decoder(
        pool,
        manifest,
        package_dir,
        options,
        Some(&decode),
    )
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const ATTACK_STIX_PLUGIN_MANIFEST: &str =
    include_str!("../../../manifests/plugins/knowledge.attack-stix.json");

/// Rights-gated ATT&CK graph projection entry point.
///
/// The source is decoded by the existing pinned-file ToolRun (which checks the
/// exact source commit and SHA-256). The SQLite source-rights decision must be
/// APPROVED with metadata_only scope and required attribution. Only then are
/// whitelisted metadata objects projected into the PostgreSQL identity graph.
/// Relations remain CANDIDATE and no source or relation is auto-approved.
pub fn project_pinned_attack_stix_graph_candidates(
    runtime_pool: &Pool,
) -> Result<Value, plugin_runtime::RuntimeError> {
    let plugin_manifest: Value = serde_json::from_str(ATTACK_STIX_PLUGIN_MANIFEST)
        .map_err(|error| runtime_error("attack_stix_manifest_invalid", error.to_string()))?;
    plugin_runtime::validate_stix_source_rights(runtime_pool, &plugin_manifest)?;

    let plugin_id = plugin_manifest["id"]
        .as_str()
        .ok_or_else(|| runtime_error("attack_stix_manifest_invalid", "plugin id is missing"))?;
    let plugin_version = plugin_manifest["version"].as_str().ok_or_else(|| {
        runtime_error("attack_stix_manifest_invalid", "plugin version is missing")
    })?;
    let source_url = plugin_manifest
        .pointer("/source/path")
        .and_then(Value::as_str)
        .ok_or_else(|| runtime_error("attack_stix_manifest_invalid", "source path is missing"))?;
    let source_commit = plugin_manifest
        .pointer("/capabilities/0/provides/kinds/catalog_entry/source_commit")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            runtime_error(
                "attack_stix_manifest_invalid",
                "pinned source commit is missing",
            )
        })?;
    let license_identifier = plugin_manifest["license"].as_str().ok_or_else(|| {
        runtime_error(
            "attack_stix_manifest_invalid",
            "license identifier is missing",
        )
    })?;

    let rights = plugin_runtime::source_rights::source_rights(
        runtime_pool,
        plugin_id,
        plugin_version,
        source_url,
        Some(source_commit),
    )?
    .ok_or_else(|| {
        runtime_error(
            "attack_stix_rights_missing",
            "source rights record is missing",
        )
    })?;
    if rights.rights_status != "APPROVED"
        || rights.storage_scope != "metadata_only"
        || rights.license_identifier != license_identifier
        || rights.reviewer.trim().is_empty()
        || rights.reviewed_at.trim().is_empty()
        || (rights.attribution_required
            && rights.attribution_text.as_deref().is_none_or(str::is_empty))
    {
        return Err(runtime_error(
            "attack_stix_rights_scope_invalid",
            "ATT&CK graph projection requires an exact APPROVED metadata_only rights record with complete attribution",
        ));
    }

    let package_dir = repo_root().join(source_url);
    let decoded = run_stix_decoder_tool(runtime_pool, &plugin_manifest, &package_dir)?;
    if decoded.graph_objects.is_empty() {
        return Err(runtime_error(
            "attack_stix_graph_objects_missing",
            "pinned ATT&CK ToolRun returned no graph projection objects",
        ));
    }

    let homepage = plugin_manifest["homepage"].as_str().ok_or_else(|| {
        runtime_error(
            "attack_stix_manifest_invalid",
            "official source homepage is missing",
        )
    })?;
    let bundle_bytes = decoded.source_bytes;
    let bundle_sha256 = decoded.source_sha256.clone();
    let pg_pool = intel_db::open_pool(&intel_db::PgConfig::default()).map_err(|error| {
        runtime_error("attack_stix_graph_database_unavailable", error.to_string())
    })?;
    let projection = intel_db::knowledge_graph::project_stix_relationship_candidates(
        &pg_pool,
        &intel_db::knowledge_graph::StixProjectionSource {
            source_system: plugin_id.to_string(),
            source_version: plugin_version.to_string(),
            source_commit: source_commit.to_string(),
            source_uri: homepage.to_string(),
            bundle_sha256: bundle_sha256.clone(),
            license_identifier: rights.license_identifier,
            attribution_text: rights.attribution_text,
        },
        &decoded.graph_objects,
    )
    .map_err(|error| runtime_error("attack_stix_graph_projection_failed", error.to_string()))?;

    serde_json::to_value(projection)
        .map_err(|error| runtime_error("attack_stix_graph_report_invalid", error.to_string()))
        .map(|mut value| {
            if let Some(object) = value.as_object_mut() {
                object.insert("source_bytes".to_string(), json!(bundle_bytes));
                object.insert("source_commit".to_string(), json!(source_commit));
                object.insert("source_sha256".to_string(), json!(bundle_sha256));
                object.insert("rights_scope".to_string(), json!("metadata_only"));
                object.insert("relation_review_status".to_string(), json!("CANDIDATE"));
                object.insert("write_performed".to_string(), json!(true));
            }
            value
        })
}
