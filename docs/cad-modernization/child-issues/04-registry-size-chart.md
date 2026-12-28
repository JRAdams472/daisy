# Draft child issue: registry-owned standard size chart

> Drafted by discovery #31 · not approved · depends on measurement registry v1

## Scope

Implement the size chart as specified in the grading decision:
registry-owned data defining complete measurement sets per named size,
making "size 12" mean one consistent thing across all garments.

- chart data: for each named size, full registry-keyed measurement values
  (synthetic, internally consistent proportions);
- profile creation from size: client/kernel lookup, replacing per-pattern
  default assembly;
- `sizeIndex` retained as the banding selector indexing the chart;
- canonical patterns unchanged (select banding stays as-is).

## Implementation steps

1. Author the chart data with documented proportional consistency rules.
2. Kernel API: chart lookup, size listing.
3. Client: create-profile-from-size flow.
4. Evidence: creating size-12 profiles for all three canonical garments
   produces consistent bodies; golden comparisons.

## Negative cases

- unknown size names fail closed;
- chart entries missing registry keys are integrity-test failures;
- user overrides after chart seeding are profile data, never chart writes;
- mixed chart/registry versions fail with controlled diagnostics.

## Acceptance

1. One authoritative meaning per named size across all canonical garments.
2. Chart is data, not schema; versioning per the versioning policy.
3. Full verification matrix, coverage, proof.

## Conformance

Conforms to the grading decision (option D phased, A as permanent floor).
No expression-language change.
