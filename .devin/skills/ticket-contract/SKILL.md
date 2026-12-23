---
name: ticket-contract
description: Author Daisy GitHub issues as implementation contracts — Scope, Implementation steps, Negative cases, Acceptance, and architecture conformance. Use whenever creating or refining issues, phase scope, or acceptance criteria for this repo.
---

# Ticket contract (GitHub issue authoring)

Every issue is the contract the implementer works against. Tickets written
this way land cleanly because the implementer never has to guess scope or
invent checks.

## Required sections

1. **Header** — phase or milestone context, branch name, and relevant
   plan/specification paths.
2. **Scope** — what lands, bounded. Name the crates, modules, schema
   surfaces, client surfaces, migrations, or workflow surfaces being
   added or changed, not just the goal.
3. **Implementation steps** — the leverage section:
   - name the files/modules/spec sections to read first;
   - name the transformation, not just the outcome;
   - call out contracts to preserve (for example: patterns remain data,
     millimetres remain canonical, generated TypeScript stays in sync,
     private patterns do not become enumerable through lifecycle APIs).
4. **Negative cases** — the deny/error/no-op matrix to prove. Examples:
   invalid expressions reject without partial evaluation, dependency
   cycles fail cleanly, unauthorized users cannot read private patterns,
   rejected/rescinded submissions do not appear canonical, malformed
   schema payloads do not panic the kernel.
5. **Acceptance** — testable bullets, one check each. Completion proof
   maps 1:1 to this list; write bullets that can be run, not merely
   inspected.
6. **Conformance line** — for example `Conforms docs/specification.md §3;
   pattern-schema v0; invariants: data-not-code, canonical millimetres.`

## Single-contract rule

One contract per issue. If an issue must carry a second contract (for
example a security-remediation item piggybacking on a phase), the second
contract gets its own top-level section with partitioned acceptance
bullets and named prerequisite issues — never blended into the primary
scope.

## Anti-patterns

- Scope written as outcomes with no named files, crates, schema surfaces,
  or transformations.
- Acceptance bullets that cannot be checked by running a command, test,
  UI flow, or API request.
- Missing negative cases on security-adjacent, parser/evaluator,
  lifecycle, migration, or schema-validation work.
- Proof bullets copied from another issue without updating commands,
  surfaces, or expected results.
