---
name: milestone-hardening
description: Run the Daisy major-stage hardening gate — OWASP review, application hardening, and architecture-drift check — before a phase or milestone can be closed. Use when a phase's implementation merges or when asked to harden/review the current attack surface.
---

# Milestone hardening gate (required before major-stage close)

Every major stage ends with a deep-dive hardening pass — not just the
final release. The gate is smaller and cheaper per phase than a single
end-of-program review, and findings surface while the attack surface is
still small.

A "major stage" means each N-phase in `docs/specification.md`, any
milestone that crosses multiple issues, and any security-sensitive
feature launch.

## Required review

1. **OWASP review** of the stage's attack surface (Top 10 as applicable):
   injection, broken access control, cryptographic failures,
   authentication/session weaknesses, security misconfiguration,
   vulnerable or outdated dependencies, logging failures, SSRF on
   outbound integrations, upload/file handling, and unsafe deserialization
   or parser behavior.
2. **Daisy-specific safety invariants:**
   - patterns are data, never executable user code;
   - expression evaluation is total: no eval, no loops, no unbounded
     recursion, no resource-exhaustion path;
   - personal measurements and project content must not appear in logs,
     screenshots, CI output, or issue evidence unless intentionally
     synthetic;
   - canonical millimetres and schema validation cannot be bypassed;
   - generated TypeScript bindings must match the Rust schema.
3. **Application hardening:** error-model consistency, rate limits,
   timeouts, input-validation coverage, memory/complexity limits for
   expressions and geometry, secrets handling, dependency review
   (free/OSS, preferably published at least 7 days), and migration or
   rollback safety when those surfaces exist.
4. **Architecture overview:** compare code with `docs/specification.md`,
   `docs/pattern-schema-v0.md`, and applicable `docs/decisions/*.md`.
   Drift is fixed or escalated as a governing-document/ADR amendment with
   explicit user approval; never merged silently.
5. **Findings post as a comment on the governing GitHub issue or
   milestone issue.** Critical findings are fixed before close; the rest
   become GitHub issues. **A major stage is not complete until its
   hardening-gate comment exists.**

## Evidence expectations

The hardening comment should include the review date, commit SHA, files
or surfaces reviewed, dependency/audit commands run, findings by severity,
and links to any follow-up issues. If no issues are found, say so
explicitly rather than omitting the gate.
