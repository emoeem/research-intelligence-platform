# 04 - Tool Registry Audit

## Baseline

- 31 JSON and 22 YAML Tool Manifests exist under `manifests/tools/`.
- The Rust `tool-registry` crate provides manifest validation and canonical hash
  operations.
- Legacy RTIS tool registry data exists outside the repository-native manifest
  surface and must not remain an independent authority.

## Convergence decision

`manifests/tools/` will be the repository-native source for shipped definitions.
Legacy RTIS tool data may provide compatibility or migration input only. Runtime
registration, health, version and execution state must flow through
`tool_registry::Registry`.
