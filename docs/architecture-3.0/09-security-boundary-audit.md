# 09 - Security Boundary Audit

External security tools must not execute against targets unless the caller
provides explicit authorization and the target is within allowlisted scope.

Existing controls to preserve:

- target and CIDR allowlists
- egress policy
- timeout and concurrency limits
- container capability and filesystem restrictions
- audit/trace correlation
- cancellation and retry state
- evidence and artifact linkage
