# P2 Tool Acceptance Matrix

Date: 2026-12-01  
Status: **PARTIAL — identity audit complete; only two narrow host capabilities verified**

The read-only identity audit covered all 13 requested capabilities. It did not install packages, run target scans, update templates, or execute exploitation.

| Capability | Host identity | RIP acceptance state | Gate / disposition |
|---|---|---|---|
| Subfinder | /usr/bin/subfinder v2.17.0, MIT, SHA-256 pinned | INSTALLED / NOT REGISTERED | Fixed argv, passive-mode policy, target authorization and egress tests required |
| ProjectDiscovery httpx | Not installed; /usr/bin/httpx is Encode Python HTTPX 0.29.0 | BLOCKED | Do not bind the Python httpx executable as ProjectDiscovery httpx |
| ffuf | /usr/bin/ffuf git-20260926-8d65e037, MIT | INSTALLED / NOT REGISTERED | Explicit authorized target scope, rate/concurrency caps and fixed argv required |
| sqlmap | /usr/bin/sqlmap 1.10.11, GPL-2.0-or-later | BLOCKED | Active exploitation capability; no registration until separately approved scoped execution design |
| Naabu | /usr/bin/naabu 2.7.0, GPL-3.0 | INSTALLED / NOT REGISTERED | Network scope, rate, concurrency and egress enforcement required |
| DNSx | /usr/bin/dnsx 1.3.1, MIT | INSTALLED / NOT REGISTERED | Resolver policy and egress enforcement required |
| Amass | /usr/bin/amass v5.1.3, Apache-2.0 | INSTALLED / NOT REGISTERED | Passive and active modes must be distinct capabilities |
| Nuclei | /usr/bin/nuclei v3.11.1, MIT | CONTAINER MANIFEST ONLY | Host presence does not authorize native registration; template source/license and update pinning remain separate |
| Katana | /usr/bin/katana v1.8.0, MIT | INSTALLED / NOT REGISTERED | Authorized scope, crawl depth, rate limits and egress required |
| Trivy | /usr/bin/trivy 0.76.2, Apache-2.0, binary hash pinned | VERIFIED / NARROWLY REGISTERED | Fixed local config-only scan; do not widen to vulnerability DB scans without review |
| Semgrep | User uv tool 1.187.0, full tool/runtime/rule identity pinned | VERIFIED / NARROWLY REGISTERED | Single local Python file + one local eval rule; not a general Python security audit |
| Interactsh | /usr/bin/interactsh-client 1.4.1, MIT | INSTALLED / NOT REGISTERED | External callback service requires explicit opt-in and outbound egress policy |
| OWASP ZAP | /usr/share/zaproxy/zap.sh package 2.17.0, Apache-2.0 | CONTAINER MANIFEST ONLY | Launcher hash is not Java runtime identity; no host-native registration |

## Common acceptance gates

Every future registration must include upstream/license evidence, executable/package identity, version and SHA-256, fixed argv, typed schemas, bounded output, timeout/cancellation/resource limits, safe temp handling, ToolRun/Evidence mapping, positive/negative/timeout/policy-denial tests, and actual network boundary enforcement. A `network:none` manifest field alone is not an OS-level sandbox.

Source evidence: `../P2-HOST-TOOL-IDENTITY-AUDIT-2026-12-01.md` and `../RIP3-HOST-TOOL-INVENTORY-2026-12-01.md`.
