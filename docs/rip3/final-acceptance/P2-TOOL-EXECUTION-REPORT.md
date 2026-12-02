# P2 Tool Execution Report

Date: 2026-12-01  
Status: **PARTIAL — identity and narrow registration checks only**

## Executed

- Read-only executable, package owner, package integrity, runtime version and SHA-256 audit for 13 capabilities.
- `pacman -Qkk` reported zero modified files for the 12 checked system packages.
- Corrected the ProjectDiscovery httpx identity collision: installed `/usr/bin/httpx` is Encode Python HTTPX, not ProjectDiscovery httpx.
- Confirmed Trivy's registered scope remains fixed local `trivy config` on a staged configuration file.
- Confirmed Semgrep's registered scope remains one staged local Python file with a single repository-local rule; its full uv tool/runtime/rule identity is pinned.
- Confirmed existing Nuclei and ZAP manifests are container-oriented, not host-native registrations.

## Not executed by design

No target discovery, network scanning, fuzzing, exploitation, callback service, template updates, package installation or host manifest widening was performed. These are not safe to enable merely because binaries are installed.

## Acceptance decision

P2 is not complete. The host identity-discovery subtask is complete. Remaining registrations must be accepted one by one after scope, argv, schemas, egress, budgets, cancellation, Evidence mapping and denial tests are present. The matrix is the source of truth for current disposition.
