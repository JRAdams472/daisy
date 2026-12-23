---
name: milestone-planning
description: Plan a Daisy phase without drifting from the specification, schema, or recorded architecture decisions. Use whenever creating or refining a phase plan, GitHub issue scope, or implementation approach — reads the governing documents first and flags deviations instead of silently changing direction.
---

# Milestone planning (anti-drift)

Daisy's architecture is anchored by `docs/specification.md`,
`docs/pattern-schema-v0.md`, and `docs/retrospective.md`. Plans that
quietly change those commitments are defects — this procedure exists to
catch them before implementation.

## Before writing any plan

1. Read `AGENTS.md` — workflow, proof, coverage, and security rules are
   binding.
2. Read `docs/specification.md` — phase ordering, acceptance boundaries,
   architecture commitments, and open risks.
3. Read `docs/pattern-schema-v0.md` when the work touches pattern data,
   expressions, pieces, operations, or TypeScript bindings.
4. Read `docs/retrospective.md` when the work relies on evaluator, delta,
   geometry, or design-operation semantics.
5. Read every applicable `docs/decisions/NNNN-*.md` once architecture
   decision records exist. ADRs supersede older prose when they conflict.
6. Read the full GitHub issue — Scope and Acceptance bullets are the
   contract, not the title.

## While planning

- Cite the governing document or ADR each implementation step conforms
  to. If a step cannot be expressed within the current architecture,
  that is a signal to stop — not an obstacle to route around.
- Never silently substitute locked choices: no executable user pattern
  code, no second schema source of truth, no browser-only evaluator fork,
  no unit-system shortcuts, no unauthenticated access path "just for
  now", and no secrets or personal measurements in logs or evidence.
- Reused implementation patterns are fine; reused architectural decisions
  must be checked against Daisy's documents. A choice made in another
  codebase does not apply here merely because it worked there.
- Keep kernel work portable across native Rust and `wasm32`; do not add
  server-only or DOM-only dependencies to `pattern-kernel` unless an ADR
  explicitly changes the one-kernel/two-targets commitment.

## When a deviation is genuinely needed

1. Name the specification, schema, retrospective lesson, or ADR it
   conflicts with and explain why the current decision fails.
2. Propose the governing-document amendment or ADR in the plan/PR. Mark
   superseded ADRs clearly and link both ways.
3. Get explicit user approval before implementing the deviation. The
   amendment lands in the same or a preceding PR, never after the code.

## Checklist for a conforming plan

- [ ] GitHub issue read in full; planned scope matches the issue, not
      memory or a stale plan document.
- [ ] Every implementation step names the governing document or ADR it
      conforms to.
- [ ] Acceptance bullets are executable checks, not inspection-only
      aspirations.
- [ ] Negative cases are explicit for validation, authorization,
      lifecycle, parser/evaluator, and schema-migration work.
- [ ] Proof-of-completion plan states which command output, test run,
      screenshot, CI link, or runtime evidence proves each acceptance
      bullet.
- [ ] Coverage impact is planned; no new feature is left at zero
      coverage.
- [ ] The phase ends with the required hardening gate (OWASP +
      application hardening + architecture-drift review) before close.
