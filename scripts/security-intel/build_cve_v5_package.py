#!/usr/bin/env python3
"""Build a CVE List V5 package from the pinned cvelistV5 daily release zip.

Extracts the requested year windows from the release zip (each record is a
per-CVE JSON file, CVE Record 5.x schema), merges them into one
cve-records-v5.json the cvelist_v5_json parser consumes, and records
provenance (release tag + asset sha256 + HEAD commit pin) in README.md.
Records are copied verbatim as catalog metadata; nothing is executed."""
from __future__ import annotations
import argparse, hashlib, io, json, shutil, zipfile
from pathlib import Path

UPSTREAM = "https://github.com/CVEProject/cvelistV5"


def open_record_zip(asset: Path) -> zipfile.ZipFile:
    """打开记录 zip：上游 release 资产是 zip 套 zip（外层只含 cves.zip）。"""
    outer = zipfile.ZipFile(asset)
    members = [n for n in outer.namelist() if n.lower().endswith(".zip")]
    if len(members) == 1:
        inner = outer.read(members[0])
        return zipfile.ZipFile(io.BytesIO(inner))
    return outer


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--release-zip", type=Path, required=True,
                    help="cvelistV5 daily release asset (all_CVEs zip)")
    ap.add_argument("--release-tag", required=True,
                    help="release tag (pin identity, e.g. cve_2026-11-29_1700Z)")
    ap.add_argument("--commit", required=True, help="40-char HEAD commit at fetch time")
    ap.add_argument("--years", default="2025,2026",
                    help="year windows to merge (comma separated)")
    ap.add_argument("--output-dir", type=Path, default=Path("target/cve-v5-package"))
    ap.add_argument("--force", action="store_true")
    a = ap.parse_args()

    if len(a.commit) != 40 or not all(c in "0123456789abcdef" for c in a.commit.lower()):
        raise SystemExit("commit must be a 40-char hex sha")
    years = [y.strip() for y in a.years.split(",") if y.strip()]
    if not years:
        raise SystemExit("--years must name at least one year window")
    asset = a.release_zip.expanduser().resolve(strict=True)
    digest = hashlib.sha256(asset.read_bytes()).hexdigest()
    output = a.output_dir.expanduser().resolve()
    if output.exists() and not a.force:
        raise SystemExit(f"output directory already exists (pass --force to replace): {output}")

    records: dict[str, dict] = {}
    with open_record_zip(asset) as zf:
        wanted = tuple(f"cves/{y}/" for y in years)
        names = [n for n in zf.namelist() if n.startswith(wanted) and n.endswith(".json")]
        if not names:
            raise SystemExit(f"no per-CVE JSON files under {wanted} in the release zip")
        for name in names:
            raw = zf.read(name)
            doc = json.loads(raw)
            if doc.get("dataType") != "CVE_RECORD":
                continue
            meta = doc.get("cveMetadata") or {}
            cve_id = meta.get("cveId")
            if not cve_id or cve_id in records:
                continue
            records[cve_id] = doc
    if not records:
        raise SystemExit("no CVE_RECORD documents extracted")
    ordered = [records[k] for k in sorted(records)]
    merged = {
        "dataVersion": "5.1",
        "count": len(ordered),
        "years": years,
        "cveRecords": ordered,
    }

    if output.exists():
        shutil.rmtree(output)
    output.mkdir(parents=True)
    (output / "cve-records-v5.json").write_text(
        json.dumps(merged, ensure_ascii=False), encoding="utf-8")
    readme = (
        "# CVE List V5 snapshot package\n\n"
        f"Upstream: {UPSTREAM}\n"
        f"Release tag: `{a.release_tag}`\n"
        f"HEAD commit pin: `{a.commit.lower()}`\n"
        f"Asset sha256: `{digest}`\n"
        f"Year windows: `{','.join(years)}`\n"
        f"Records: `{len(ordered)}` (state preserved verbatim: PUBLISHED/REJECTED/...)\n\n"
        "metadata_only: 官方描述/受影响产品/引用计数为目录事实；CVSS 与 PoC 状态\n"
        "不在此源断言（not assessed），可利用性判断一律由 KEV/PoCIndex 等其他源承担。\n"
    )
    (output / "README.md").write_text(readme, encoding="utf-8")
    print(json.dumps({
        "package": str(output),
        "release_tag": a.release_tag,
        "commit": a.commit.lower(),
        "asset_sha256": digest,
        "years": years,
        "records": len(ordered),
        "merged_bytes": (output / "cve-records-v5.json").stat().st_size,
    }, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
