#!/usr/bin/env python3
"""Build the OWASP Cheat Sheet Series knowledge package from a pinned checkout.

Copies only cheatsheets/*.md documents into docs/ (named package-relative
path required by validate rule 3). Provenance (commit + per-file sha256)
lands in README.md. Metadata/document ingestion only: guidance text is
documentation to be reviewed, never executed."""
from __future__ import annotations
import argparse, hashlib, json, shutil
from pathlib import Path

UPSTREAM = "https://github.com/OWASP/CheatSheetSeries"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--source-dir", type=Path, required=True,
                    help="extracted upstream checkout (tar.gz of the pinned commit)")
    ap.add_argument("--commit", required=True, help="40-char pinned commit")
    ap.add_argument("--output-dir", type=Path, default=Path("target/owasp-package"))
    ap.add_argument("--force", action="store_true")
    a = ap.parse_args()

    if len(a.commit) != 40 or not all(c in "0123456789abcdef" for c in a.commit.lower()):
        raise SystemExit("commit must be a 40-char hex sha")
    source = a.source_dir.expanduser().resolve(strict=True)
    sheets_dir = source / "cheatsheets"
    if not sheets_dir.is_dir():
        raise SystemExit(f"no cheatsheets/ directory under {source}")
    output = a.output_dir.expanduser().resolve()
    if output.exists() and not a.force:
        raise SystemExit(f"output directory already exists (pass --force to replace): {output}")
    if output.exists():
        shutil.rmtree(output)
    output.mkdir(parents=True)
    copied: list[tuple[str, str]] = []
    for md in sorted(sheets_dir.glob("*.md")):
        rel = Path("docs") / md.name
        dest = output / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(md, dest)
        digest = hashlib.sha256(dest.read_bytes()).hexdigest()
        copied.append((str(rel), digest))
    if not copied:
        raise SystemExit("no markdown cheat sheets found under cheatsheets/")
    lines = "\n".join(f"- `{rel}` sha256:{digest}" for rel, digest in copied[:20])
    readme = (
        "# OWASP Cheat Sheet Series snapshot package\n\n"
        f"Upstream: {UPSTREAM}\n"
        f"Pinned commit: `{a.commit.lower()}`\n"
        f"License: CC-BY-SA-4.0 (per upstream repository)\n"
        f"Documents: `{len(copied)}` (cheatsheets/*.md only; assets excluded)\n\n"
        "document_markdown ingestion: 应用安全实践指南按文档名条目化，先审后用；\n"
        "正文为安全开发/防御建议文档，从不作为可执行内容处理。\n\n"
        f"First 20 files with sha256:\n{lines}\n"
    )
    (output / "README.md").write_text(readme, encoding="utf-8")
    print(json.dumps({
        "package": str(output),
        "commit": a.commit.lower(),
        "documents": len(copied),
        "package_bytes": sum(p.stat().st_size for p in output.rglob("*") if p.is_file()),
    }, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
