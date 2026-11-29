#!/usr/bin/env python3
"""Build the MITRE ATT&CK STIX package from a pinned upstream snapshot.

The source file must be enterprise-attack.json downloaded from the pinned
commit of mitre-attack/attack-stix-data. The builder validates the STIX
bundle shape, records provenance (commit + sha256) in README.md, and emits
the package the knowledge.attack-stix manifest references. Read-only on the
source; never executes bundle content."""
from __future__ import annotations
import argparse, hashlib, json, shutil
from pathlib import Path

UPSTREAM = "https://github.com/mitre-attack/attack-stix-data"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--source-file", type=Path, required=True,
                    help="enterprise-attack.json downloaded from the pinned commit")
    ap.add_argument("--commit", required=True, help="40-char pinned commit")
    ap.add_argument("--output-dir", type=Path, default=Path("target/attack-stix-package"))
    ap.add_argument("--force", action="store_true")
    a = ap.parse_args()

    if len(a.commit) != 40 or not all(c in "0123456789abcdef" for c in a.commit.lower()):
        raise SystemExit("commit must be a 40-char hex sha")
    source = a.source_file.expanduser().resolve(strict=True)
    digest = hashlib.sha256(source.read_bytes()).hexdigest()
    bundle = json.loads(source.read_text(encoding="utf-8"))
    if bundle.get("type") != "bundle" or not isinstance(bundle.get("objects"), list):
        raise SystemExit("source is not a STIX bundle")
    techniques = [
        o for o in bundle["objects"]
        if o.get("type") == "attack-pattern"
        and not o.get("revoked") and not o.get("x_mitre_deprecated")
        and any(r.get("source_name") == "mitre-attack" and r.get("external_id")
                for r in o.get("external_references", []) if isinstance(r, dict))
    ]
    if not techniques:
        raise SystemExit("bundle has no active attack-pattern objects")

    output = a.output_dir.expanduser().resolve()
    if output.exists() and not a.force:
        raise SystemExit(f"output directory already exists (pass --force to replace): {output}")
    if output.exists():
        shutil.rmtree(output)
    output.mkdir(parents=True)
    shutil.copy2(source, output / "enterprise-attack.json")
    readme = (
        "# MITRE ATT&CK STIX snapshot package\n\n"
        f"Upstream: {UPSTREAM}\n"
        f"Pinned commit: `{a.commit.lower()}`\n"
        f"Bundle sha256: `{digest}`\n"
        f"Active attack-pattern techniques: `{len(techniques)}`\n\n"
        "metadata_only: 技术名称/官方描述/kill chain 阶段/平台为目录事实；\n"
        "不含任何可执行内容，不推断适用性。\n"
    )
    (output / "README.md").write_text(readme, encoding="utf-8")
    print(json.dumps({
        "package": str(output),
        "commit": a.commit.lower(),
        "bundle_sha256": digest,
        "techniques": len(techniques),
    }, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
