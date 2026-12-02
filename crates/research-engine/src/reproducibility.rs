//! Versioned research-run manifest and deterministic reproducibility assessment.
//!
//! This module records what is needed to reconstruct a run. It deliberately
//! distinguishes audit reconstruction, execution replay readiness and result
//! comparison; a manifest is not proof that an external service will return the
//! same result, especially for non-deterministic model providers.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// SHA-256 string validation is strict to prevent ambiguous digest formats.
fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

/// One document included in a retrieval snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetrievedDocument {
    /// Stable document/evidence identifier.
    pub document_id: String,
    /// One-based rank in the retrieval result.
    pub rank: u32,
    /// SHA-256 of the exact retrieved source content.
    pub content_sha256: String,
}

/// Immutable inputs and execution identity captured for one research run.
///
/// Optional fields are intentional: older or partially instrumented runs can
/// still be represented, but assessment reports every missing requirement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResearchRunManifest {
    /// Manifest schema version.
    pub schema_version: String,
    /// Stable run identifier.
    pub run_id: String,
    /// Fixed UTC timestamp at which the manifest was sealed.
    pub captured_at: String,
    /// Hash of the original task input.
    #[serde(default)]
    pub task_input_sha256: Option<String>,
    /// Hash of normalized task input.
    #[serde(default)]
    pub normalized_input_sha256: Option<String>,
    /// Hash of the generated research plan.
    #[serde(default)]
    pub research_plan_sha256: Option<String>,
    /// Planner implementation/version.
    #[serde(default)]
    pub planner_version: Option<String>,
    /// Prompt bundle/version digest.
    #[serde(default)]
    pub prompt_bundle_sha256: Option<String>,
    /// Model provider identifier.
    #[serde(default)]
    pub model_provider: Option<String>,
    /// Exact model identifier/version.
    #[serde(default)]
    pub model_id: Option<String>,
    /// Hash of model parameters, including temperature and sampling settings.
    #[serde(default)]
    pub model_parameters_sha256: Option<String>,
    /// Digest of the tool manifest set used by the run.
    #[serde(default)]
    pub tool_manifest_digest: Option<String>,
    /// Tool ID to exact executable/binary SHA-256.
    #[serde(default)]
    pub tool_binary_digests: BTreeMap<String, String>,
    /// Execution location: host, container, or mixed.
    pub execution_mode: String,
    /// Runtime implementation/version identity.
    #[serde(default)]
    pub runtime_digest: Option<String>,
    /// Container image digest when a container or mixed runtime was used.
    #[serde(default)]
    pub container_digest: Option<String>,
    /// Retrieval index generation/version.
    #[serde(default)]
    pub retrieval_index_version: Option<String>,
    /// Immutable knowledge corpus snapshot digest.
    #[serde(default)]
    pub knowledge_snapshot_digest: Option<String>,
    /// Documents and exact content hashes returned by retrieval.
    #[serde(default)]
    pub retrieved_documents: Vec<RetrievedDocument>,
    /// Source/evidence ID to exact content SHA-256.
    #[serde(default)]
    pub source_evidence_hashes: BTreeMap<String, String>,
    /// Workflow definition version or digest.
    #[serde(default)]
    pub workflow_definition_version: Option<String>,
    /// Hash of the complete execution trace.
    #[serde(default)]
    pub execution_trace_sha256: Option<String>,
    /// Hash of captured runtime/environment metadata.
    #[serde(default)]
    pub environment_metadata_sha256: Option<String>,
    /// Hash of the final report/artifact.
    #[serde(default)]
    pub final_report_sha256: Option<String>,
    /// Whether any model or external call in the run was non-deterministic.
    #[serde(default)]
    pub nondeterministic_components: Vec<String>,
}

/// Whether a required group of reproducibility facts is present.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReproducibilityState {
    /// All required metadata for this dimension is present and well-formed.
    Complete,
    /// At least one required item is absent or invalid.
    Incomplete,
    /// This run cannot be replayed under the recorded execution constraints.
    Blocked,
}

/// Explicitly separate levels of reproducibility.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReproducibilityAssessment {
    /// Audit reconstruction from the recorded run metadata.
    pub audit_reconstruction: ReproducibilityState,
    /// Readiness to re-execute with the recorded tools/runtime/model settings.
    pub execution_replay: ReproducibilityState,
    /// Ability to compare the resulting artifacts by digest.
    pub result_comparison: ReproducibilityState,
    /// Missing or invalid fields, in stable lexical order.
    pub missing_fields: Vec<String>,
    /// Digest of the canonical serialized manifest.
    pub manifest_sha256: String,
    /// True when the manifest records non-deterministic components.
    pub contains_nondeterminism: bool,
    /// Explicit note preventing byte-identical replay guarantees for LLMs.
    pub replay_note: String,
}

impl ReproducibilityAssessment {
    /// Full reproducibility metadata is present only when all three levels are complete.
    pub fn is_complete(&self) -> bool {
        self.audit_reconstruction == ReproducibilityState::Complete
            && self.execution_replay == ReproducibilityState::Complete
            && self.result_comparison == ReproducibilityState::Complete
    }
}

/// Assess the manifest without executing tools, models or network operations.
pub fn assess_manifest(
    manifest: &ResearchRunManifest,
) -> Result<ReproducibilityAssessment, String> {
    if manifest.schema_version != "1" {
        return Err(format!(
            "unsupported research run manifest schema_version: {}",
            manifest.schema_version
        ));
    }
    if manifest.run_id.trim().is_empty() || manifest.captured_at.trim().is_empty() {
        return Err("run_id and captured_at must be non-empty".to_string());
    }

    let mut missing = Vec::new();
    fn require_text(missing: &mut Vec<String>, name: &str, value: &Option<String>) {
        if value.as_deref().is_none_or(|item| item.trim().is_empty()) {
            missing.push(name.to_string());
        }
    }
    fn require_digest(missing: &mut Vec<String>, name: &str, value: &Option<String>) {
        if value.as_deref().is_none_or(|item| !valid_sha256(item)) {
            missing.push(name.to_string());
        }
    }

    require_digest(
        &mut missing,
        "task_input_sha256",
        &manifest.task_input_sha256,
    );
    require_digest(
        &mut missing,
        "normalized_input_sha256",
        &manifest.normalized_input_sha256,
    );
    require_digest(
        &mut missing,
        "research_plan_sha256",
        &manifest.research_plan_sha256,
    );
    require_text(&mut missing, "planner_version", &manifest.planner_version);
    require_digest(
        &mut missing,
        "prompt_bundle_sha256",
        &manifest.prompt_bundle_sha256,
    );
    require_text(&mut missing, "model_provider", &manifest.model_provider);
    require_text(&mut missing, "model_id", &manifest.model_id);
    require_digest(
        &mut missing,
        "model_parameters_sha256",
        &manifest.model_parameters_sha256,
    );
    require_digest(
        &mut missing,
        "tool_manifest_digest",
        &manifest.tool_manifest_digest,
    );
    if !matches!(
        manifest.execution_mode.as_str(),
        "host" | "container" | "mixed"
    ) {
        return Err(format!(
            "unsupported execution_mode: {}",
            manifest.execution_mode
        ));
    }
    require_text(&mut missing, "runtime_digest", &manifest.runtime_digest);
    require_text(
        &mut missing,
        "retrieval_index_version",
        &manifest.retrieval_index_version,
    );
    require_digest(
        &mut missing,
        "knowledge_snapshot_digest",
        &manifest.knowledge_snapshot_digest,
    );
    require_text(
        &mut missing,
        "workflow_definition_version",
        &manifest.workflow_definition_version,
    );
    require_digest(
        &mut missing,
        "execution_trace_sha256",
        &manifest.execution_trace_sha256,
    );
    require_digest(
        &mut missing,
        "environment_metadata_sha256",
        &manifest.environment_metadata_sha256,
    );
    require_digest(
        &mut missing,
        "final_report_sha256",
        &manifest.final_report_sha256,
    );

    for (tool_id, digest) in &manifest.tool_binary_digests {
        if tool_id.trim().is_empty() || !valid_sha256(digest) {
            missing.push(format!("tool_binary_digests[{tool_id}]"));
        }
    }
    if manifest.tool_binary_digests.is_empty() {
        missing.push("tool_binary_digests".to_string());
    }
    if matches!(manifest.execution_mode.as_str(), "container" | "mixed")
        && manifest
            .container_digest
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        missing.push("container_digest".to_string());
    }
    for (source_id, digest) in &manifest.source_evidence_hashes {
        if source_id.trim().is_empty() || !valid_sha256(digest) {
            missing.push(format!("source_evidence_hashes[{source_id}]"));
        }
    }
    if manifest.source_evidence_hashes.is_empty() {
        missing.push("source_evidence_hashes".to_string());
    }
    for (index, document) in manifest.retrieved_documents.iter().enumerate() {
        if document.document_id.trim().is_empty()
            || document.rank == 0
            || !valid_sha256(&document.content_sha256)
        {
            missing.push(format!("retrieved_documents[{index}]"));
        }
    }
    if manifest.retrieved_documents.is_empty() {
        missing.push("retrieved_documents".to_string());
    }

    missing.sort();
    missing.dedup();

    let audit_fields = [
        "task_input_sha256",
        "normalized_input_sha256",
        "research_plan_sha256",
        "planner_version",
        "prompt_bundle_sha256",
        "model_provider",
        "model_id",
        "model_parameters_sha256",
        "tool_manifest_digest",
        "execution_mode",
        "runtime_digest",
        "retrieval_index_version",
        "knowledge_snapshot_digest",
        "workflow_definition_version",
        "execution_trace_sha256",
        "environment_metadata_sha256",
        "final_report_sha256",
        "retrieved_documents",
        "source_evidence_hashes",
    ];
    let audit_complete = audit_fields.iter().all(|field| {
        !missing
            .iter()
            .any(|item| item == field || item.starts_with(&format!("{field}[")))
    });
    let replay_complete = audit_complete
        && !missing
            .iter()
            .any(|item| item == "tool_binary_digests" || item.starts_with("tool_binary_digests["))
        && (manifest.execution_mode == "host"
            || manifest
                .container_digest
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty()));

    let canonical = serde_json::to_vec(manifest)
        .map_err(|error| format!("serialize reproducibility manifest: {error}"))?;
    let digest = Sha256::digest(canonical);
    let manifest_sha256 = format!("{digest:x}");
    let contains_nondeterminism = !manifest.nondeterministic_components.is_empty();

    let audit_reconstruction = if audit_complete {
        ReproducibilityState::Complete
    } else {
        ReproducibilityState::Incomplete
    };
    let execution_replay = if replay_complete {
        ReproducibilityState::Complete
    } else if audit_complete {
        ReproducibilityState::Blocked
    } else {
        ReproducibilityState::Incomplete
    };
    let result_comparison = if audit_complete
        && manifest
            .final_report_sha256
            .as_deref()
            .is_some_and(valid_sha256)
    {
        ReproducibilityState::Complete
    } else {
        ReproducibilityState::Incomplete
    };

    Ok(ReproducibilityAssessment {
        audit_reconstruction,
        execution_replay,
        result_comparison,
        missing_fields: missing,
        manifest_sha256,
        contains_nondeterminism,
        replay_note: if contains_nondeterminism {
            "Replay inputs and outputs are auditable, but non-deterministic model/external calls may produce different text or ordering; compare recorded artifacts and report diffs instead of requiring byte-identical output.".to_string()
        } else {
            "Manifest completeness records replay inputs; an actual replay must still be executed and its outputs compared.".to_string()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(byte: char) -> String {
        std::iter::repeat_n(byte, 64).collect()
    }

    fn complete_manifest() -> ResearchRunManifest {
        ResearchRunManifest {
            schema_version: "1".into(),
            run_id: "run-001".into(),
            captured_at: "2026-12-01T00:00:00Z".into(),
            task_input_sha256: Some(digest('a')),
            normalized_input_sha256: Some(digest('b')),
            research_plan_sha256: Some(digest('c')),
            planner_version: Some("planner/1.2.0".into()),
            prompt_bundle_sha256: Some(digest('d')),
            model_provider: Some("provider-x".into()),
            model_id: Some("model-y-2026-11".into()),
            model_parameters_sha256: Some(digest('e')),
            tool_manifest_digest: Some(digest('f')),
            execution_mode: "container".into(),
            tool_binary_digests: BTreeMap::from([("tool-x".into(), digest('1'))]),
            runtime_digest: Some("rust/1.99.1".into()),
            container_digest: Some("sha256:container".into()),
            retrieval_index_version: Some("index-42".into()),
            knowledge_snapshot_digest: Some(digest('2')),
            retrieved_documents: vec![RetrievedDocument {
                document_id: "doc-1".into(),
                rank: 1,
                content_sha256: digest('3'),
            }],
            source_evidence_hashes: BTreeMap::from([("ev-1".into(), digest('4'))]),
            workflow_definition_version: Some("research-workflow/3".into()),
            execution_trace_sha256: Some(digest('5')),
            environment_metadata_sha256: Some(digest('6')),
            final_report_sha256: Some(digest('7')),
            nondeterministic_components: vec!["model-provider:provider-x".into()],
        }
    }

    #[test]
    fn complete_manifest_distinguishes_audit_replay_and_result_comparison() {
        let result = assess_manifest(&complete_manifest()).unwrap();
        assert!(result.is_complete());
        assert_eq!(result.audit_reconstruction, ReproducibilityState::Complete);
        assert_eq!(result.execution_replay, ReproducibilityState::Complete);
        assert_eq!(result.result_comparison, ReproducibilityState::Complete);
        assert!(result.contains_nondeterminism);
        assert!(result.replay_note.contains("byte-identical"));
        assert_eq!(result.manifest_sha256.len(), 64);
    }

    #[test]
    fn incomplete_manifest_lists_missing_inputs_and_is_not_replayable() {
        let mut manifest = complete_manifest();
        manifest.tool_binary_digests.clear();
        manifest.container_digest = None;
        manifest.final_report_sha256 = None;
        let result = assess_manifest(&manifest).unwrap();
        assert_eq!(
            result.audit_reconstruction,
            ReproducibilityState::Incomplete
        );
        assert_eq!(result.execution_replay, ReproducibilityState::Incomplete);
        assert_eq!(result.result_comparison, ReproducibilityState::Incomplete);
        assert!(result
            .missing_fields
            .contains(&"tool_binary_digests".into()));
        assert!(result.missing_fields.contains(&"container_digest".into()));
        assert!(result
            .missing_fields
            .contains(&"final_report_sha256".into()));
        assert!(!result.is_complete());
    }

    #[test]
    fn audit_complete_but_missing_runtime_replay_digest_is_blocked() {
        let mut manifest = complete_manifest();
        manifest.container_digest = None;
        let result = assess_manifest(&manifest).unwrap();
        assert_eq!(result.audit_reconstruction, ReproducibilityState::Complete);
        assert_eq!(result.execution_replay, ReproducibilityState::Blocked);
        assert_eq!(result.result_comparison, ReproducibilityState::Complete);
        assert!(!result.is_complete());
    }

    #[test]
    fn canonical_manifest_digest_changes_when_a_recorded_input_changes() {
        let manifest = complete_manifest();
        let first = assess_manifest(&manifest).unwrap().manifest_sha256;
        let mut changed = manifest;
        changed.model_id = Some("model-y-2026-12".into());
        let second = assess_manifest(&changed).unwrap().manifest_sha256;
        assert_ne!(first, second);
    }

    #[test]
    fn uppercase_sha256_is_rejected_to_match_persisted_pin_constraints() {
        let mut manifest = complete_manifest();
        manifest.task_input_sha256 = Some("A".repeat(64));
        let assessment = assess_manifest(&manifest).unwrap();
        assert!(assessment
            .missing_fields
            .contains(&"task_input_sha256".to_string()));
        assert!(!assessment.is_complete());
    }

    #[test]
    fn host_native_execution_does_not_require_a_container_digest() {
        let mut manifest = complete_manifest();
        manifest.execution_mode = "host".into();
        manifest.container_digest = None;
        let result = assess_manifest(&manifest).unwrap();
        assert!(result.is_complete());
        assert_eq!(result.execution_replay, ReproducibilityState::Complete);
        assert!(!result.missing_fields.contains(&"container_digest".into()));
    }

    #[test]
    fn unsupported_execution_mode_is_rejected() {
        let mut manifest = complete_manifest();
        manifest.execution_mode = "remote-unknown".into();
        assert!(assess_manifest(&manifest).is_err());
    }

    #[test]
    fn unsupported_manifest_version_is_rejected() {
        let mut manifest = complete_manifest();
        manifest.schema_version = "2".into();
        assert!(assess_manifest(&manifest).is_err());
    }
}
