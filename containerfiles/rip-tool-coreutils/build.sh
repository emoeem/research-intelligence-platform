#!/bin/sh
set -eu

cd "$(dirname "$0")/../.."

rust_anything="${RUST_ANYTHING_BIN:-rust-anything}"
"$rust_anything" build rust/rip-core-hash

stage_dir="containerfiles/rip-tool-coreutils/native/rip_core_hash"
mkdir -p "$stage_dir"
install -m 0644 rust/rip-core-hash/python/rip_core_hash/__init__.py "$stage_dir/__init__.py"
install -m 0755 rust/rip-core-hash/python/rip_core_hash/_native.abi3.so "$stage_dir/_native.abi3.so"

podman build --pull=never \
  -t localhost/rip-tool-coreutils:latest \
  -f containerfiles/rip-tool-coreutils/Containerfile \
  containerfiles/rip-tool-coreutils/
