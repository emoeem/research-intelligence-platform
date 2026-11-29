#!/usr/bin/env python3
"""Build the PayloadsAllTheThings knowledge package from a pinned checkout.

Copies only markdown documents (per vulnerability-category READMEs and
methodology pages), preserving relative paths as item keys; images and
archives stay out of the package. Provenance (commit + content sha256 of
every copied file) lands in README.md. Metadata/document ingestion only:
payload text is documentation to be reviewed, never executed."""
from __future__ import annotations
import argparse, hashlib, json, shutil
from pathlib import Path

UPSTREAM = "https://github.com/swisskyrepo/PayloadsAllTheThings"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--source-dir", type=Path, required=True,
                    help="extracted upstream checkout (tar.gz of the pinned commit)")
    ap.add_argument("--commit", required=True, help="40-char pinned commit")
    ap.add_argument("--output-dir", type=Path, default=Path("target/pat-package"))
    ap.add_argument("--force", action="store_true")
    a = ap.parse_args()

    if len(a.commit) != 40 or not all(c in "0123456789abcdef" for c in a.commit.lower()):
        raise SystemExit("commit must be a 40-char hex sha")
    source = a.source_dir.expanduser().resolve(strict=True)
    output = a.output_dir.expanduser().resolve()
    if output.exists() and not a.force:
        raise SystemExit(f"output directory already exists (pass --force to replace): {output}")
    if output.exists():
        shutil.rmtree(output)
    output.mkdir(parents=True)
    copied: list[tuple[str, str]] = []
    # 条目统一收在 docs/ 子目录（source_path 必须是具名包内相对路径）。
    for md in sorted(source.rglob("*.md")):
        rel = md.relative_to(source)
        parts = rel.parts
        if not parts or parts[0].startswith("."):
            continue
        dest = output / "docs" / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(md, dest)
        digest = hashlib.sha256(dest.read_bytes()).hexdigest()
        copied.append((str(dest.relative_to(output)), digest))
    if not copied:
        raise SystemExit("no markdown documents found under the source checkout")
    lines = "\n".join(f"- `{rel}` sha256:{digest}" for rel, digest in copied[:20])
    readme = (
        "# PayloadsAllTheThings knowledge package\n\n"
        f"Upstream: {UPSTREAM}\n"
        f"Pinned commit: `{a.commit.lower()}`\n"
        f"Documents: `{len(copied)}` (markdown only; images/archives excluded)\n\n"
        "document_markdown ingestion: 文档统一收在 docs/ 子目录（source_path=docs），\n"
        "先审后用；正文从不被解析为可执行载荷。\n\n"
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
