# Evaluator Accuracy Report

Date: 2026-12-01  
Status: **INCOMPLETE — independent ground truth/adjudication is not yet available as a complete input**

The existing evaluator's structural dimensions cannot establish factual accuracy. Evidence presence, a valid citation anchor or a non-empty source URL does not prove that the evidence entails the claim.

## Required accuracy model

Every extracted claim must be assessed against independently reviewable evidence and a ground-truth/adjudication record:

- Claim identity and normalized claim text.
- Evidence IDs and immutable source hashes.
- Claim/evidence alignment and citation-text alignment.
- Entailment and contradiction findings.
- Adjudication state: SUPPORTED, PARTIALLY_SUPPORTED, CONTRADICTED, UNSUPPORTED or UNASSESSED.
- Reviewer identity, decision time, rationale and independent ground-truth reference.
- Explicit distinction between human adjudication, independent external verification and model-generated suggestions.

## Non-negotiable rules

- AI self-evaluation is not independent truth verification.
- A citation existing is not proof that the citation supports the claim.
- Missing ground truth must produce INCOMPLETE/UNASSESSED, not a synthetic score.
- Accuracy denominators must include unsupported and contradicted claims; exclusions require explicit reasons.
- Reviewer and evidence provenance must be immutable and auditable.

## Current disposition

Do not report Accuracy as PASS. The current structural evaluator does not have a complete, independently adjudicated claim-level dataset and reviewer-backed API contract. Implementing a score without those records would create false assurance.
