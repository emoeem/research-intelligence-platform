# Evaluator Quality Dimension Gap Report

Date: 2026-12-01
Status: INCOMPLETE

## Current implemented structural dimensions

The current evaluator has six structural/traceability dimensions:

- Completeness.
- Evidence Coverage.
- Citation Anchor Integrity.
- Provenance Coverage.
- Consistency.
- Freshness.

These checks are useful but do not prove factual correctness or reproducibility.

## Missing dimensions

### Accuracy

No independent claim-level Ground Truth set is currently connected to the evaluator. Citation existence and evidence linkage cannot be used as a proxy for truth. Accuracy must remain UNASSESSED until claims have independent human or trusted-source labels and a documented verification method.

Required next steps:

1. Define a versioned Claim schema.
2. Create independent claim-to-evidence support/contradiction labels.
3. Bind reviewer identity and source provenance to each assessment.
4. Separate supported, partially supported, contradicted, unsupported and unassessed states.
5. Evaluate on a held-out labeled set; never score the model's own unsupported self-assessment as Ground Truth.

### Source Quality

Source provenance and rights metadata exist in parts of the platform, but the evaluator does not yet consume a complete, versioned source-quality assessment for every Evidence item.

Required next steps:

1. Define source-quality dimensions and weights.
2. Join each Evidence source to an approved source assessment.
3. Distinguish authority, authenticity, primary-source status, freshness, attribution, license and independent corroboration.
4. Preserve per-dimension evidence and explanations.
5. Keep unknown or unreviewed sources UNASSESSED, not default-high.

### Full Reproducibility

Current evidence and trace metadata do not yet guarantee a complete Research Run manifest with all model, prompt, tool, runtime, retrieval, knowledge snapshot and artifact digests.

Required next steps:

1. Define a versioned Research Run Manifest.
2. Capture exact planner/model/provider/parameter/prompt identifiers.
3. Capture tool manifest, binary and runtime/container digests.
4. Capture retrieval index version, document IDs, rankings and source content hashes.
5. Capture input/output artifacts and execution trace hashes.
6. Distinguish audit reconstruction, execution replay and result reproducibility.
7. Report nondeterministic model differences rather than claiming byte-identical replay.

## Final gate

Evaluator must return INCOMPLETE if any mandatory dimension is missing. PASS requires all mandatory dimensions to have independently supported assessments and satisfy documented thresholds. The current evaluator must not be described as Accuracy-, Source Quality- or Reproducibility-complete.


## 2026-12-01 final acceptance breakdown

The three missing dimensions now have separate acceptance reports under
`final-acceptance/`:

- `EVALUATOR-ACCURACY-REPORT.md`: claim-level entailment/contradiction and
  independent ground-truth adjudication requirements.
- `EVALUATOR-SOURCE-QUALITY-REPORT.md`: source authority, authenticity,
  primary-source status, provenance, freshness, attribution, license and
  corroboration.
- `EVALUATOR-REPRODUCIBILITY-REPORT.md`: full research-run manifest, audit
  reconstruction, execution replay and result comparison.

No synthetic score or PASS was added. The current evaluator remains
`INCOMPLETE` until these data contracts and independent assessment records
are implemented and populated.

## 2026-12-02 report-generation integration

The P5 completed-plan reporting path now projects plan observations into the
frozen Report IR v1, registers each exact-byte Evidence snapshot as a Tool
Engine Artifact, stores the report idempotently, and links it to the research
task. A report-specific evaluation endpoint validates the stored IR and
surfaces the missing Accuracy, Source Quality, and Reproducibility inputs; it
does not reuse citation presence as a correctness score.

This closes the plan-to-stored-report projection and completeness read path,
not the AI synthesis gap: the generated report is deterministic, contains no
Findings, and does not invoke an LLM. A full Agent/Workflow-produced report,
claim-level assessments, calibrated Source Quality, and a production-like
PostgreSQL end-to-end run remain open. The integration test is wired to the
disposable PostgreSQL service in CI; a local run without `RP_TEST_PG_DSN`
skips the database portion.
