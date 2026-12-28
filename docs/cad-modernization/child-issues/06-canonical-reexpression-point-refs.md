# Draft child issue: canonical re-expression using point references and len()

> Drafted by discovery #31 · not approved until created as a real issue

## Scope

Re-express the canonical bodice and trouser constructions using the
existing `point("name").x/.y` references and `len()` measurement instead
of the 45 manual derived positional helper parameters, as evidenced by
`docs/cad-modernization/expression-language-audit.md`.

Correctness proof: golden-fixture equality. Evaluated geometry must be
identical for every canonical fixture — this is a semantic-neutral
re-expression, not a redraft.

## Implementation steps

1. Map each positional helper parameter to the point-reference/len form
   it duplicates, in dependency order.
2. Rewrite expressions; delete helpers that become unused.
3. Golden equality evidence across the canonical measurement matrix
   (size12/large24 fixtures) on native and wasm.
4. Dependency-graph validation: cycle detection through point() and len()
   exercised and passing.

## Negative cases

- any fixture deviation is a stop-and-diagnose, never a tolerance bump;
- helper deletion must not strand references;
- cycle-introducing rewrites must fail validation loudly.

## Acceptance

1. Identical evaluated geometry for all canonical fixtures, both targets.
2. Derived-parameter count substantially reduced; readability improved
   by review.
3. The audit updated with post-migration usage measurements.
4. Full verification matrix, proof of completion.

## Conformance

No language change, no schema change — uses existing total forms only.
