# RIP 3.0 STIX Library Evaluation

Review date: 2026-12-01  
Scope: replace the handwritten STIX bundle parsing in the existing ATT&CK
catalog ingestion path. No dependency was installed or added in this review.

## Candidate comparison

| Candidate | Official evidence | Assessment |
|---|---|---|
| OASIS `stix2` Python package | [PyPI package metadata](https://pypi.org/project/stix2/), [OASIS repository](https://github.com/oasis-open/cti-python-stix2), [STIX 2.1 specification](https://docs.oasis-open.org/cti/stix/v2.1/os/stix-v2.1-os.html) | Preferred parser. Version 3.0.2 supports STIX 2.1 and Python >=3.10, uses BSD-3-Clause, and is maintained under the OASIS CTI TC Open Repository. PyPI metadata showed active maintainers and repository updates in November 2026. Required dependencies are `pytz`, `requests`, `simplejson`, and `stix2-patterns>=2.1.2`; TAXII and semantic extras are optional and not needed for local bundle parsing. |
| Rust crate `stix2` | [crates.io metadata](https://crates.io/crates/stix2), [repository](https://github.com/CSPF-Founder/darwis-taxii) | Not selected. As of review it had two versions, v0.1.1, low download volume, edition 2024 and no declared MSRV. It is too new to replace the current parser without additional maturity and compatibility evidence. |

## Decision

Use OASIS `stix2` for STIX 2.1 decoding and validation through the existing
trusted Python Worker Protocol. Keep ATT&CK-specific projection
(Technique IDs, revoked/deprecated policy, source attribution and internal
catalog fields) as product logic; do not build a second STIX object parser.
The worker must be offline for this operation: no TAXII extra, network fetch,
or dynamic source resolution.

Dependency delivery, if implemented, belongs in the existing
`workers/python/requirements.in` and hash-pinned `requirements.lock.txt`, using
the project venv/uv workflow. Do not use global pip. Because this review did not
change the dependency manifest, no install or lock refresh was performed.

## Implementation follow-up (2026-12-01)

The subsequent implementation added `stix2==3.0.2` to `requirements.in`,
resolved with the existing lock as a constraint, hash-locked the result, and
installed it into the project `.venv` only. Python 3.14.10 successfully imported
the package and the worker test suite covers STIX 2.1 custom properties,
duplicate JSON keys, malformed objects, input bounds, and deterministic output.
The parser-only dependency closure does not enable the optional TAXII or
semantic extras.

Installed metadata reports BSD for `stix2`, BSD classifier for
`stix2-patterns`, BSD for `antlr4-python3-runtime`, MIT for `pytz`,
Apache-2.0 for `requests`, MIT OR AFL-2.1 for `simplejson`, MPL-2.0 for
`certifi`, MIT for `charset-normalizer`, BSD-3-Clause for `idna`, and MIT for
`urllib3`. The strict-license helper did not extract packages from uv's
hash-locked format, so those licenses were checked from the selected venv's
distribution metadata rather than treating the helper's empty result as an
audit pass. The local offline vulnerability-pattern scanner recognized all 29
locked entries and reported no matches; it is only a smoke layer, not a live
advisory check.

## Current acceptance status

The decoder now runs through the Python Worker Protocol and a Tool Engine
ToolRun owned by `plugin-orchestrator`; direct ingestion and source sync share
that path. Rights, ingest permission, and upstream commit pin checks precede
dispatch. Synthetic STIX 2.1 ToolRun and source-rights tests pass. The original
review items for real pinned ATT&CK package reconciliation, evidence-backed
relationship mapping, interoperable STIX import/export, and Skill graph
relations remain open; the 706 active-technique count has not been certified
against the pinned upstream package.

## Integration boundary and acceptance

`plugin-runtime` does not depend on `tool-engine`; `plugin-orchestrator` now
owns the decoder dispatch. Keep that boundary: do not add a subprocess call
inside ingestion. The worker returns bounded validated records to the existing
Rust projection, and both direct ingestion and source sync use the same
orchestration path.

1. The worker reads only the pinned local package path, read-only, under the
   existing source size limit; it validates the bundle with `stix2` and emits
   bounded normalized catalog records plus source object IDs/locations.
2. The Rust ingestion path consumes those normalized records; the raw pinned
   bundle remains the provenance source. No direct database writes, second
   index, or network retrieval is introduced.
3. Keep the existing business gates: reject malformed bundles, missing or
   duplicate ATT&CK external IDs, invalid required fields, and source commit
   mismatch; exclude revoked/deprecated techniques explicitly.
4. Regression tests cover STIX 2.1, MITRE `x_mitre_*` custom properties,
   malformed objects, duplicate IDs, size limits, deterministic output, and
   unchanged active-technique counts for the pinned fixture.
5. Before real-source ingestion, independently approve source rights and
   verify a clean offline environment rebuild. Protocol dispatch, resolved
   dependency metadata, and Python 3.14 compatibility are verified locally;
   they do not substitute for upstream license approval or real-source
   reconciliation.

The library evaluation and synthetic worker integration are complete; P4 is
not. ATT&CK relationship mapping, interoperable STIX import/export, real-source
reconciliation, and Skill graph relations remain open.


## 2026-12-01 real pinned-source reconciliation

The fixed MITRE ATT&CK Enterprise v20.1 source was subsequently checked against
its dereferenced upstream commit and exercised through the real RIP ToolRun
ingestion path in an ephemeral acceptance database. The local bundle is
byte-identical to upstream (55,277,605 bytes; SHA-256
`539a843a7b53ed9749740b2123dddae3726b1a4831841c32aca740b011b910b5`).
STIX2 3.0.2 validation succeeded. The source contained 26,699 objects and 867
attack-pattern objects; 149 were revoked and 12 deprecated. The exact active
projection contains 706 valid unique ATT&CK IDs (227 base techniques and 479
sub-techniques), with no missing, invalid or duplicate active IDs. The actual
RIP ToolRun dry-run and isolated write both returned 706 catalog entries, and
all 706 persisted rows had empty bodies under metadata-only rights.

The pinned MITRE license evidence and exact attribution were approved only in
the ephemeral acceptance database. No production source-rights record or
production ingestion was written. See
`P4-ATTACK-COUNT-RECONCILIATION-2026-12-01.md`.

This closes real ATT&CK count reconciliation and isolated decoder/ingestion
acceptance. It does not implement general STIX Import/Export or ATT&CK
relationship ingestion.


## 2026-12-01 generic STIX 2.1 interoperability implementation

A second Tool Manifest, `rip.knowledge.stix.interop`, now provides generic offline
STIX 2.1 import validation/normalization and standards-compliant Bundle export.
It is dispatched through `plugin-orchestrator` and the existing Tool Engine /
Python Worker Protocol with host environment inheritance disabled.

- Import validates the Bundle with OASIS `stix2`, rejects duplicate JSON keys,
  duplicate STIX IDs, malformed objects and non-2.1 input, and preserves the
  normalized STIX object fields including custom properties, external references,
  marking definitions and object marking references.
- Relationship objects are preserved. Source/target references absent from the
  supplied Bundle are reported as unresolved; the importer does not invent
  missing objects.
- Export validates each supplied object, rejects duplicate IDs and unsupported
  object types, constructs a STIX 2.1 Bundle, reparses it, and returns the
  serialized Bundle plus SHA-256.
- Import/export are validation and conversion ToolRuns only. They do not write
  PostgreSQL, approve source rights, create entity identities, attach Evidence,
  or approve graph relationships.
- Tests cover round-trip import/export, Relationship, marking-definition,
  object marking references, custom ATT&CK properties, external references,
  duplicate keys/IDs, invalid versions and unresolved relationship endpoints.
  The real `plugin-orchestrator` integration test executes three ToolRuns for
  import → export → import.

This closes the generic STIX 2.1 format interoperability worker and ToolRun
slice. P4 remains partial until validated objects are mapped into the typed
knowledge graph as reviewable candidates, with Evidence/provenance and source
rights gates, and the export projection reads approved graph state.
