# Draft child issue: seam-allowance and piece validation contract

> Drafted by discovery #31 · not approved work until the user creates it as a real issue

## Scope

Define and implement the validation contract for the behaviors the
adversarial catalog classifies as unspecified (`docs/cad-modernization/seam-allowance-adversarial-catalog.md`):

1. **negative allowances**: reject in structural validation — meaningless
   in production, currently accepted silently with bizarre output;
2. **self-intersecting piece boundaries**: detect and fail closed with a
   controlled diagnostic naming the piece (currently silently produces
   meaningless geometry);
3. **miter-limit semantics**: document the `3 × max allowance` bridge
   fallback as the contract or adjust it deliberately; decide whether
   the limit belongs in documentation only or is configurable;
4. **zero and tiny allowances / tiny edges**: decide tolerance policy —
   recommended: zero allowance is valid (edge without allowance), tiny
   positive values pass through, sub-epsilon edges already error;
5. **vertex-notch orientation**: specify which incident edge tangent wins
   at boundary vertices (recommended: angle bisector of the incident
   tangents) and implement;
6. **notch/allowance interaction**: decide whether deep notches must be
   validated against the allowance boundary or documented as independent
   overlay markings.

## Implementation steps

1. Write the semantics decisions into `docs/pattern-schema-v0.md` or a
   kernel behavior doc before coding — this is a contract-first issue.
2. Implement validation in the kernel structural-validation pass so
   server-side submission validation inherits it.
3. Regression tests per decision, reusing the catalog fixtures.

## Negative cases

- negative, NaN, and infinite allowances rejected with controlled errors;
- bowtie/figure-eight boundaries rejected naming the piece;
- near-self-intersecting (touching within epsilon) behavior specified;
- degenerate miter cases at exactly the limit boundary.

## Acceptance

1. Every catalog row classified "unspecified" has a documented contract
   and executable coverage.
2. Validation failures surface through the client as controlled error
   states, not panics or silent wrong geometry.
3. Canonical garments validate clean unchanged.
4. Full verification matrix, coverage floor, proof of completion.

## Conformance

Conforms to fail-closed validation doctrine; no schema change (decisions
are semantics of existing fields).
