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
2026-04-25 to the on-fold positions — exactly `drillFromTip` along the real
fold — with user approval. Verification: perpendicular distance from the
corrected drill to the tip-to-mid fold line is 0.000045 mm; along-fold
distance is exactly 12.000 mm. All other fixture positions are unchanged.
