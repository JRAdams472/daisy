# Draft child issue: winding-consistent seam-allowance outward determination

> Drafted by discovery #31 · not approved work until the user creates it as a real issue

## Scope

Fix the production-critical seam-allowance inversion documented in
`docs/cad-modernization/seam-allowance-adversarial-catalog.md` §2:
`compute_seam_allowance_boundary` decides offset direction per edge by
testing edge midpoints against the piece centroid, which fails for edges
inside narrow concavities (notch voids, slit openings, deep cut-outs) and
offsets the allowance **into the fabric**.

The fix: determine outward from polygon winding consistently for every
edge of a simple polygon, using the winding sign already computed in the
same function. Specify and implement reflex-vertex join behavior in the
same contract: at concave (reflex) vertices the miter direction differs
from convex joins, and the same `3 × allowance` bounded bridge fallback
applies.

## Implementation steps

1. Replace the centroid heuristic with winding-consistent normal
   determination; keep behavior identical for convex pieces (proven by
   existing golden and adversarial tests passing unchanged).
2. Specify reflex-vertex join semantics in code comments and the print
   docs: offset direction, miter vs bridge at reflex joins, bounded
   fallback.
3. Add golden regression fixtures: the U-shaped and deep-notch fixtures
   from the catalog, asserting notch-interior edges offset into the void,
   plus a neckline-like shallow concave curve fixture proving canonical
   garment behavior is unchanged.
4. Verify print output for canonical garments is byte-identical or
   visually identical (evidence captures), since canonical pieces are
   centroid-compatible today.

## Negative cases

- self-intersecting polygons remain controlled errors or are explicitly
  rejected by validation (coordinate with the validation contract issue);
- degenerate winding (zero signed area) must fail closed rather than
  pick an arbitrary sign;
- mixed convex/concave pieces with multiple disjoint concavities.

## Acceptance

1. U-shaped and deep-notch fixtures produce allowances expanding into the
   void everywhere, with executable golden evidence.
2. All pre-existing kernel, print, golden, and adversarial tests pass
   unchanged (convex behavior preserved).
3. Reflex-vertex join semantics documented and test-covered.
4. Canonical print output visually unchanged (evidence comparison).
5. Full verification matrix, coverage floor, proof of completion.

## Conformance

Conforms to the catalog's correctness analysis and the true-offset seam
allowance doctrine in `docs/retrospective.md` §8. No schema change.
