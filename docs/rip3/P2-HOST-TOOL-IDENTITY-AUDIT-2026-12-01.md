# P2 Host Tool Identity Audit

Date: 2026-12-01
Scope: read-only local executable, package ownership, package integrity, version and SHA-256 checks. No target scans, network probes, exploit attempts, template updates, or package installation were performed.

## Findings

| Requested capability | Local executable / package | Runtime version | SHA-256 (executable or launcher) | Package / license | Decision |
|---|---|---:|---|---|---|
| Subfinder | /usr/bin/subfinder, subfinder | v2.17.0 | `84a15c7e62fa8bdd3991d0451c0411e0cd06df0ca1248bc54fbba6c21fdee6d2` | `1:v2.14.0.r128.g7f07803a-1`, MIT | Installed; package integrity clean; registration still requires manifest/argv/policy review |
| ProjectDiscovery httpx | **Not installed at /usr/bin/httpx** | N/A | N/A | The `httpx` command belongs to `python-httpx 0.29.0-1`, upstream encode/httpx, BSD-3-Clause | **BLOCKED**; do not register this command as ProjectDiscovery httpx |
| ffuf | /usr/bin/ffuf, ffuf | git-20260926-8d65e037 | `2a74dc92e1d159083eaabff49bfea35f74b0c4f2c60973fc6402a4ac4952a2b4` | `1:v2.3.0.r7.g8d65e03-1`, MIT | Installed; package integrity clean; fixed argv and scope gate required |
| sqlmap | /usr/bin/sqlmap, sqlmap | 1.10.11#stable | `8f7cb32d1ecf7f8957e04eb02b735bc8b3140ef0fe41aebf1c659234c7c799e4` | `1.10.11-1`, GPL-2.0-or-later | Installed; high-risk active testing; no registration until explicit scoped execution design |
| Naabu | /usr/bin/naabu, naabu | 2.7.0 | `d049296f7c49dbafa517e30b07d769917534851e88159cc0012695dcf78916fb` | `1:v2.6.1.r206.gd74d055-1`, GPL-3.0 | Installed; package integrity clean; active network capability remains gated |
| DNSx | /usr/bin/dnsx, dnsx | 1.3.1 | `278777506344c6a3cac8c85211263b74026906938c620e6c0e11eb9a5924a811` | `1:v1.2.1.r500.gf98967b-1`, MIT | Installed; package integrity clean; resolver/egress policy required |
| Amass | /usr/bin/amass, amass | v5.1.3 | `4789089e22ea1628d60b1bc79c5b00b0f8e14337cabbc1b3ac94456f6a10ee64` | `3:v5.1.3.r0.ga284d25-1`, Apache-2.0 | Installed; package integrity clean; passive/active modes must be separated |
| Nuclei | /usr/bin/nuclei, nuclei | v3.11.1 | `05a54b2a2bc2fdf02e74fecd7979e409a79d6499614db912db40e12d3493530b` | `2:v3.11.1.r915.ge169d3b-1`, MIT | Installed; existing Manifest remains container-oriented; do not infer host-native registration |
| Katana | /usr/bin/katana, katana | v1.8.0 | `40686de131ac1063e092802592cda6a5e3cc5e4f47927e313a8367186d9a5d97` | `1:v1.8.0.r211.g732936b3-1`, MIT | Installed; package integrity clean; crawling requires target scope and rate limits |
| Trivy | /usr/bin/trivy, trivy | 0.76.2 | `4f285f999767068ece9be5a5d1dd3eabd8c523c632d0c185b13a194c637e7e4` | `0.76.2-1.1`, Apache-2.0 | Existing narrow host registration verified; local config-only scan |
| Semgrep | /home/emo/.local/share/uv/tools/semgrep/bin/semgrep | 1.187.0 | `4c40af20bbb4850634cbbc9adf6f2bd94a87b16dac95fd3cf1ab41e1667bda01` (entrypoint only) | uv tool environment | Existing narrow host registration verified separately by full tool-tree/runtime/rule digest; local single-file Python rule only |
| Interactsh | /usr/bin/interactsh-client, interactsh-client | 1.4.1 | `055ed3ba675c08943e5209f61cf3d7fe062c24e6546d925ae6537528d0a994cb` | `v1.4.1.r21.gdae508c-1`, MIT | Installed; external callback service and network behavior require separate opt-in and egress policy |
| OWASP ZAP | /usr/share/zaproxy/zap.sh | package 2.17.0 | `14cbae7c389e1b9fdbfe43dab82163f44e486a391792f1fc74e77e7092f38999` (launcher) | `2.17.0-4`, Apache-2.0 | Installed; existing Manifest remains container-oriented; launcher hash is not a Java runtime identity |

## Package integrity

`pacman -Qkk` reported zero modified files for all 12 pacman packages checked: subfinder, python-httpx, ffuf, sqlmap, naabu, dnsx, amass, nuclei, katana-pd, trivy, interactsh-client, and zaproxy.

Semgrep is installed as an isolated uv tool. Its CLI entrypoint hash above is not a substitute for the full tool environment identity; the existing Semgrep guard checks the tool tree, Python runtime tree and local rule digest.

## Corrections to the prior inventory

1. The installed `httpx` executable is the Encode Python HTTPX command, not ProjectDiscovery httpx. ProjectDiscovery httpx must remain DISCOVERED / NOT INSTALLED until a distinct binary is installed and fingerprinted.
2. Subfinder's executable reports v2.17.0 although the package release string is v2.14.0.r128...; package integrity is clean. Record both values rather than conflating package release metadata with upstream runtime version.
3. Naabu, DNSx, Amass and Katana runtime versions were verified independently and differ from package release labels in some cases.
4. A clean package integrity check proves installed files match the package database; it does not prove the binary is safe, correctly configured for RIP, or approved for execution.

## P2 registration gate

No new tool was registered by this audit. The following remain required per tool before enablement:

- Canonical upstream project and license evidence.
- Exact executable path, package identity, runtime version and SHA-256.
- Reviewed fixed argv; no shell interpolation or arbitrary caller-controlled flags.
- Typed input/output schemas and bounded output.
- Explicit target scope, network egress, DNS, rate and concurrency controls where applicable.
- Timeout, cancellation, resource ceilings and safe temporary-file handling.
- ToolRun trace and Evidence provenance mapping.
- Positive, negative, timeout and policy-denial tests.

Native runtime `network:none` metadata is not an OS network namespace. Network-capable tools must remain disabled unless the actual egress boundary is enforced by the runtime/container layer.

## Result

This audit closes the local identity-discovery subtask for the listed host installations, not P2 as a whole. Trivy and Semgrep remain the only newly verified narrow host capabilities in this batch. No arbitrary-target scanning or exploitation was enabled.
