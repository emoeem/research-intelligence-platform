#!/usr/bin/env python3
"""target 陈旧重复二进制修剪（cargo 不自动 GC 陈旧 hash 副本）。

背景：dev profile 全量 debuginfo 下每个测试/二进制 100-250MB；依赖图每次变化
（新提交、特征开关、测试矩阵变更）都会产生新 hash 副本，陈旧副本永久滞留。
本脚本按 crate 前缀分组，每组只保留 mtime 最新的一份（= 当前指纹对应的
重链产物），其余删除；同 hash 的 .d 文件随删。缺文件时 cargo 按 fingerprint
重链（依赖 rlib 均在，秒级）。

用法：python3 -I scripts/trim_target.py [--min-mb 50] [--dry-run]
口径：>50MB 的文件才参与（小文件不值得）；每组至少留一份。
"""
from __future__ import annotations

import argparse
import os
import re
import sys

MIN = 50 * 1024 * 1024
PAT = re.compile(r"^(.*?)-([0-9a-f]{16})(\.[a-z]+)?$")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--target", default="target")
    ap.add_argument("--min-mb", type=int, default=50)
    ap.add_argument("--dry-run", action="store_true")
    args = ap.parse_args()
    deps = os.path.join(args.target, "debug", "deps")
    if not os.path.isdir(deps):
        print(f"no deps dir: {deps}")
        return 1
    min_bytes = args.min_mb * 1024 * 1024
    groups: dict[str, list[tuple[float, int, str]]] = {}
    for name in os.listdir(deps):
        path = os.path.join(deps, name)
        if not os.path.isfile(path):
            continue
        size = os.path.getsize(path)
        m = PAT.match(name)
        if m and size > min_bytes:
            groups.setdefault(m.group(1), []).append(
                (os.path.getmtime(path), size, name)
            )
    freed = 0
    removed = 0
    for prefix, files in sorted(groups.items()):
        if len(files) < 2:
            continue
        files.sort()  # mtime 升序，最旧在前；每组留最新
        for _mtime, size, name in files[:-1]:
            if args.dry_run:
                print(f"[dry] {name} ({size / 2**20:.0f}M)")
            else:
                os.remove(os.path.join(deps, name))
                dfile = os.path.join(deps, name + ".d")
                if os.path.exists(dfile):
                    os.remove(dfile)
            freed += size
            removed += 1
    print(f"{'[dry] would remove' if args.dry_run else 'removed'} {removed} files, "
          f"freed {freed / 2**30:.1f}G")
    return 0


if __name__ == "__main__":
    sys.exit(main())
