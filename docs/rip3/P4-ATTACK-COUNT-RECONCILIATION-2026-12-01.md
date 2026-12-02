# ATT&CK v20.1 Real Source Count Reconciliation

Date: 2026-12-01
Source: `mitre-attack/attack-stix-data`
Domain: Enterprise ATT&CK
Release: `v20.1`
Annotated tag object: `fe094cfc533102f8eed3acefd89bb38a96fdf2c1`
Dereferenced commit: `f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7`

## Source rights evidence

The exact `LICENSE.txt` at the pinned commit was fetched from:

`https://raw.githubusercontent.com/mitre-attack/attack-stix-data/f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7/LICENSE.txt`

SHA-256:

`738144f7fb054722a4ef9d3367c51710341dc12fc574c6ac3a41daaaecd8bf5e`

The license grants non-exclusive, royalty-free use for research, development and commercial purposes, and authorizes copies when MITRE's copyright designation and license are reproduced. The chosen intake scope is `metadata_only`; the required notice is:

`© 2026 The MITRE Corporation. This work is reproduced and distributed with the permission of The MITRE Corporation.`

Official evidence: [MITRE ATT&CK STIX data LICENSE.txt](https://github.com/mitre-attack/attack-stix-data/blob/f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7/LICENSE.txt).

A source-rights APPROVED decision was recorded only in an ephemeral isolated acceptance database, with the exact release commit, license evidence hash, metadata-only scope and required attribution. No `platform*.db`, RTIS database or production runtime state was modified. The production database rights record remains unmodified and must be applied through the designated production governance process before production ingestion.

## Exact source integrity

Local source:

`target/attack-stix-package/enterprise-attack.json`

Upstream source at the pinned commit:

`https://raw.githubusercontent.com/mitre-attack/attack-stix-data/f59b03ecf828579d5f9e93683ce25b7e2e5fd9d7/enterprise-attack/enterprise-attack.json`

| Check | Local | Pinned upstream | Result |
|---|---:|---:|---|
| Bytes | 55,277,605 | 55,277,605 | MATCH |
| SHA-256 | `539a843a7b53ed9749740b2123dddae3726b1a4831841c32aca740b011b910b5` | same | MATCH |
| Byte comparison | | | MATCH |

The local package is byte-for-byte identical to the pinned upstream file.

## STIX validation and count reconciliation

The project-locked OASIS `stix2==3.0.2` library parsed the bundle successfully as STIX 2.1 `Bundle`. The existing RIP ingestion route was then exercised through the registered STIX ToolRun decoder, using an isolated SQLite database and the real local package. Both dry-run and actual isolated ingestion succeeded.

| Metric | Count |
|---|---:|
| Total STIX objects | 26,699 |
| Raw `attack-pattern` objects | 867 |
| Revoked attack patterns | 149 |
| Deprecated attack patterns | 12 |
| Active before ATT&CK ID validation | 706 |
| Active with valid MITRE ATT&CK external IDs | 706 |
| Missing MITRE external IDs among active objects | 0 |
| Invalid MITRE external IDs among active objects | 0 |
| Duplicate active MITRE external IDs | 0 |
| Unique active IDs | 706 |
| Base techniques | 227 |
| Sub-techniques | 479 |

The 149 revoked and 12 deprecated objects are disjoint under the source flags in this snapshot: 867 - 149 - 12 = 706.

## RIP ingestion projection

The real `rp-plugin ingest knowledge.attack-stix` ToolRun path returned:

- `catalog_entry`: 706
- `dry_run`: true on the dry-run pass
- `dry_run`: false on the isolated write pass
- `skipped`: 0
- `changed`: 0

Isolated database post-check:

- 706 catalog rows.
- 227 base techniques.
- 479 sub-techniques.
- 706 rows with empty body, confirming metadata-only persistence.

The temporary database and temporary plugin data directory were removed automatically after the run. The source package already present under `target/` was not changed.

## Conclusion

The previously reported 706 active Enterprise ATT&CK techniques is **confirmed for the pinned v20.1 source snapshot**, using the project's exact revoked/deprecated filtering and external-ID validation rules. The result is version-specific and must not be generalized to future ATT&CK releases or Mobile/ICS domains.

This closes the real-source count reconciliation and isolated ToolRun ingestion acceptance. It does not close production rights approval, STIX interoperability import/export, or Evidence-backed relationship mapping.
