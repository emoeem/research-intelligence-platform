# RIP 3.0 Host Tool Inventory

Date: 2026-12-01

Host capability discovery was read-only. No package installation or external
target execution was performed.

| Tool | Host result | Version evidence |
|---|---|---|
| Subfinder | Installed | v2.17.0 |
| httpx | Installed | executable probe |
| ffuf | Installed | git-20260926-8d65e037 |
| sqlmap | Installed | executable probe |
| Naabu | Installed | executable probe |
| DNSx | Installed | executable probe |
| Amass | Installed | v5.1.3 |
| Nuclei | Installed | v3.11.1 |
| Katana | Installed from BlackArch `katana-pd` | v1.8.0 package |
| Trivy | Installed from CachyOS extra | v0.76.2 |
| Semgrep | Installed with isolated `uv tool install` | v1.187.0 |
| Interactsh | Installed from BlackArch `interactsh-client` | v1.4.1 package |
| ZAP | `zaproxy` system package installed | v2.17.0; launcher `/usr/share/zaproxy/zap.sh` |

Existing Nuclei and ZAP manifests remain container-oriented and must not be
reported as host-native registrations merely because a host binary exists.
Trivy registration is limited to `trivy config` on one staged local
configuration file. The host catalog and
[`rip.security.trivy.config.json`](../../manifests/tools/rip.security.trivy.config.json)
pin `/usr/bin/trivy` SHA-256
`4f285f999767068ece9be5a5d1dd3eabd8c523c632d0c185b13a194c637e7e4e`, package
`trivy 0.76.2-1.1`, and Apache-2.0. Its fixed arguments disable check updates
and telemetry, use the embedded checks, and write a JSON artifact. A single
repository Dockerfile was used for a local offline smoke check; no external
target was contacted. The native runtime is not an OS network sandbox, so
`network: none` records the intended behavior but does not itself enforce an
egress boundary.

Semgrep is registered as a separate, narrow capability in
[`rip.security.semgrep.python.json`](../../manifests/tools/rip.security.semgrep.python.json).
It accepts one staged `.py` file up to 5 MB, uses only the repository-local
rule file, disables metrics and version checks, and writes a JSON artifact.
The native guard binds the Semgrep uv tool tree and complete uv Python runtime
to SHA-256
`96e786424ffcb94eb63b0cd284475e728b5a54afa8bf6f28d68715b6e5a5b280`, and also
checks the local rule file digest. The guard binary itself is pinned in the
Manifest and host catalog. This particular host binding must not be copied as
an available capability to another host without a fresh identity probe.

The repository-enabled Semgrep system package installs a launcher at
`/usr/bin/semgrep` that points to a missing `/usr/share/semgrep/venv`. Semgrep
is therefore invoked only from the working user-scoped uv tool environment at
`/home/emo/.local/share/uv/tools/semgrep/bin/semgrep`; no global pip
installation was used. The existing `/home/emo/.local/bin/semgrep` entry point
is not used as an identity boundary.

The other host installations are not Registry bindings. Each still requires a
pinned binary/package identity and a reviewed fixed invocation. In particular,
Katana and Interactsh, and the existing Nuclei/ZAP network scans, remain behind
their explicit scope and egress gates.


## 2026-12-01 identity-audit correction

See `P2-HOST-TOOL-IDENTITY-AUDIT-2026-12-01.md` for executable SHA-256,
package owner/license and package-integrity evidence. Critical correction:
`/usr/bin/httpx` belongs to Encode's Python HTTPX package and is not the
ProjectDiscovery HTTPX probe. ProjectDiscovery httpx is currently not installed.
Do not register the existing command as the ProjectDiscovery tool. All network
tools remain subject to per-tool fixed argv, target authorization, rate limits
and actual egress enforcement; installation alone is not registration approval.
