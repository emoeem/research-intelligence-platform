# RIP 3.0 Source License Review

Review date: 2026-12-01  
Scope: prioritized sources listed in `ASSET-COVERAGE-GAP-2026-11-30.md`.  
This is an engineering intake decision, not legal advice. No source corpus was
downloaded, copied, or imported during this review.

## Decisions

| Source | Official evidence | Intake decision | Conditions / boundary |
|---|---|---|---|
| SecLists | [Repository](https://github.com/danielmiessler/SecLists), [LICENSE](https://raw.githubusercontent.com/danielmiessler/SecLists/master/LICENSE) declares MIT. | Do not ingest or redistribute wordlists in this batch. | The repository license does not establish provenance for every contributed list. Any later resource registration must pin a commit and checksum, preserve attribution, remain local-only, and require an explicitly approved scope. No automated target use is authorized by this review. |
| OSV | [osv.dev source repository](https://github.com/google/osv.dev) declares Apache-2.0 for the software project; its [README](https://raw.githubusercontent.com/google/osv.dev/master/README.md) describes separate vulnerability data dumps. | Do not treat the code license as a blanket license for vulnerability records; no bulk dump import. | Review each data producer/source and its redistribution terms, provenance, update model, and attribution before ingestion. An API or dump being public is not by itself a data license. |
| Atomic Red Team | [Repository](https://github.com/redcanaryco/atomic-red-team), [LICENSE.txt](https://raw.githubusercontent.com/redcanaryco/atomic-red-team/master/LICENSE.txt) declares MIT. | No procedure import or execution in this batch. | The repository contains executable test procedures. License approval does not grant authorization to run them. Any future defensive catalog must retain upstream IDs and attribution, separate metadata from commands, and keep procedures non-executable by default. |
| Sigma rules | [Sigma repository](https://github.com/SigmaHQ/sigma) states rules use [Detection Rule License 1.1](https://github.com/SigmaHQ/Detection-Rule-License/blob/main/LICENSE.Detection.Rules.md); the [license overview](https://github.com/SigmaHQ/Detection-Rule-License/blob/main/README.md) identifies SPDX `DRL-1.1`. | License permits commercial use and redistribution subject to attribution; defer content ingestion until attribution is wired end-to-end. | Preserve each supplied author and requested attribution, rule URI, license identifier and license URI when redistributing rules. Results based on matches must retain supplied author attribution. Missing attribution is a hard reject, not a best-effort display. |
| HackTricks | [Official repository](https://github.com/HackTricks-wiki/hacktricks) has no GitHub-detected license; its root `LICENSE` path returned 404 during this review. | Hold all content ingestion and redistribution. Catalog metadata only, without copied excerpts or bodies. | Re-evaluate only after a clear license/permission is available for the exact content and any third-party materials. Repository visibility is not a reuse grant. |

## Shared intake gate

Before any source content is imported, the source manifest must record the
canonical upstream URL, immutable commit/tag or release, source checksum,
license expression and evidence URL, attribution requirements, content/data
provenance, rights policy, and reviewer decision. The importer must preserve
per-item provenance and reject unknown or conflicting license metadata. A
repository-level license does not automatically override licenses of embedded
datasets or third-party contributions.

This review did not change `platform*.db`, RTIS data, manifests, or runtime
registrations. P3 remains partial: OSV data-source terms and per-item
provenance, content ingestion, parser conformance, and approval workflow are
still outstanding.


## MITRE ATT&CK STIX v20.1

| Field | Decision / evidence |
|---|---|
| Official source | https://github.com/mitre-attack/attack-stix-data |
| Release | v20.1 |
| Dereferenced commit | `f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7` |
| License label | `MITRE-ATTACK-License` (source-specific, not SPDX) |
| License evidence | https://raw.githubusercontent.com/mitre-attack/attack-stix-data/f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7/LICENSE.txt |
| License evidence SHA-256 | `738144f7fb054722a4ef9d3367c51710341dc12fc574c6ac3a41daaaecd8bf5e` |
| Permitted use stated by MITRE | Research, development and commercial use; copies permitted when MITRE's copyright designation and license are reproduced |
| Intake scope | `metadata_only` |
| Attribution | Required; exact MITRE notice is preserved in the source-rights decision |
| Source package SHA-256 | `539a843a7b53ed9749740b2123dddae3726b1a4831841c32aca740b011b910b5` |
| Decision boundary | APPROVED was recorded only in an ephemeral isolated acceptance database; no production rights record or production data was changed |

The pinned source license explicitly grants the intended research/development/commercial use subject to reproducing MITRE's designation and license. The exact pinned source file was byte-compared with the local package and the real RIP STIX ToolRun decoder was exercised in an isolated database. See `P4-ATTACK-COUNT-RECONCILIATION-2026-12-01.md`.

Production ingestion remains gated until the same source-rights record is applied by the designated production governance process. No approval is inferred from repository visibility alone.
