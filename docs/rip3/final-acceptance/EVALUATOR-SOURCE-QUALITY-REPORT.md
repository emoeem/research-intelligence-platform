# Evaluator Source Quality Report

Date: 2026-12-01  
Status: **INCOMPLETE — source assessment dimensions exist, but the evaluator aggregation and calibrated thresholds are not complete**

## Required source-quality dimensions

- Authenticity and integrity (official URI, hash, pinned version/commit).
- Authority and source role (official/primary research/academic/vendor advisory/community/secondary/unknown).
- Primary-source proximity and corroboration.
- Provenance completeness and attribution.
- License/redistribution status and permitted storage scope.
- Freshness and supersession/revocation.
- Conflict and correction history.

Source category and source trust must remain separate. An official source is not automatically correct; a community source is not automatically false.

## Current disposition

Source-level rights assessments and provenance records are already modeled in the knowledge graph and source ingestion gate. They are not yet a complete, calibrated research-report Source Quality evaluator with explicit weights, thresholds, explanations and independent review.

Do not convert missing source metadata into a positive score. Unassessed/unknown must remain visible and may block final PASS.
