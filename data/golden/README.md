# Golden op fixtures

`ops-size12.json` and `ops-large.json` are the authoritative op-reproduction
artifacts required by the specification (section 4): every point position
produced by the v1 platform for each op, at the size-12 measurement profile
and one large-size profile (sizeIndex 24, which exercises the size banding
in the sleeve, bodice, and trouser generators).

Each case records the base block, the measurement profile, the op
invocations, and every labeled point position of the evaluated result.
`rust/crates/pattern-kernel/tests/ops_golden.rs` replays every case through
the kernel and requires all fixture positions to reproduce within 0.05 mm.

## Regenerating

The oracle is the archived v1 implementation. Copy
`tools/extract-ops-golden.test.ts` into the v1 checkout under
`src/design/__tests__/`, update its output paths, and run it with vitest.
Commit the regenerated files together with the kernel test result.

## Roles-targeted shiftPoints

v1 `shiftPoints` is label-targeted; Daisy is roles-targeted by design
(schema decision 1). The `shift-points-hem` case stores the Daisy
invocation in `ops` for replay; the extraction script's `v1Ops` field
records the oracle invocation over the exact labels the Daisy role scope
resolves to. Both produce identical geometry.

## Documented divergence

In v1, `slit` after `boxPleat` is a no-op because v1 detects the hem edge
by mean-y ambiguity. Daisy detects the hem through point roles plus
boundary adjacency (ADR 0003), so the `box-then-slit` case intentionally
produces the slit in Daisy where v1 produced none. Fixture comparison
still holds because the slit does not move any boxPleat output points.

## Documented correction: neckline-case drill holes (#45)

The `neckline`, `neckline-clamped`, and `bodice-compose` cases originally encoded `Front Dart Drill` positions computed
from static base-draft algebra inherited from the v1 bake pipeline. The #45
re-expression measured that those positions sit **1.52 mm off the actual
dart fold line** of the op-produced garment (the op re-anchors `Front Dart
Mid` to the new neckline geometry, so the fold the drill is meant to mark no
longer matches the static algebra). The positions were corrected on
2026-04-25 to the on-fold positions - exactly `drillFromTip` along the real
fold - with user approval. Verification: perpendicular distance from the
corrected drill to the tip-to-mid fold line is 0.000045 mm; along-fold
distance is exactly 12.000 mm. All other fixture positions are unchanged.

## Documented correction: flatCollar CF construction in the large profile (#49)

The `flat-collar` case in `ops-large.json` originally encoded `FC Outer CF`,
`FC CF Cap`, and `FC Grain CF` positions produced by a per-sample
centroid-side sign test that flipped offset direction mid-edge in the large
profile: the CF end of the collar was constructed on the wrong side, curling
up toward the neck opening (old `FC Outer CF` at y = -116.6, toward the neck,
versus collar depth y = -185 to -212 everywhere else on the band). Evidence
recorded in the #49 investigation: the pre-fix outer polyline near CF runs
(193.7,-116.6) -> (162.8,-107.4), ascending away from the band; the corrected
construction runs (169.6,-203.4) -> (153.0,-200.8), consistent with the band.
The width magnitude at CF is 45.0 mm in both, so the defect is directional,
not dimensional. The three positions were corrected on 2026-12-29 with user
approval. The size-12 fixture is unchanged: in that profile the per-sample
test never flipped, so the corrected aggregate sign decision reproduces the
original positions. Regression coverage in
`rust/crates/pattern-kernel/tests/flat_collar_corner.rs`.

## material-swatch.json

Material fidelity golden (#32): deterministic swatch metrics for the four
preset families (crispWoven, fluidWoven, heavyWoven, stretchKnit) — full
material settings, provenance documentation, tensile response at three
grain angles with per-force-level curve-to-solver mapping error, cantilever
bending deflection at two grain angles, settling behavior, and solver
approximation disclosures. Regenerate deliberately with:

    DAISY_GOLDEN_UPDATE=1 cargo test -p pattern-kernel --test material_golden -- --include-ignored

Material settings compare exactly; solver metrics compare within documented
tolerances stored in the fixture. Synthetic measurement only.
