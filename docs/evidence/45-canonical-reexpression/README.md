# Issue #45 evidence — canonical re-expression using point references and len()

All data is canonical/synthetic pattern geometry — no personal measurement
data. Captured 2026-04-25 on the issue branch.

## Bitwise equality proof (acceptance bullet 1, both targets)

The pre-migration oracle was captured with
`rust/crates/pattern-kernel/src/bin/geometry_dump.rs` (full-precision f64
output, 17 significant digits) against the pre-migration canonical files,
then compared after migration:

- `native-bitwise-comparison.txt` — every evaluated point bit-for-bit
  identical across the canonical measurement matrix (bodice size12 metric,
  trouser size12 metric, bodice size12 imperial) on the native target.
- `wasm-bitwise-comparison.txt` — same comparison through the real wasm
  kernel (`clients/web/scripts/compare-reexpression-wasm.mjs`), evaluating
  the pre-migration definitions (extracted from `main`) and the migrated
  definitions with identical measurement overrides.

Zero tolerance was used anywhere: the comparison is exact f64 equality.

## Migration measurements

| metric | before | after |
|---|---|---|
| `point()` references in canonical corpus | 0 | 93 |
| `len()` uses | 0 | 2 (`backFoldLen`, `frontFoldLen` measuring the named dart-fold segments) |
| derived parameters, bodice | 45 | 23 |
| derived parameters, trouser | 35 | 11 |
| positional helper params eliminated | — | 46 |
| canonical JSON size | — | −184 lines net |

No stranded references and no unused derived parameters remain (verified by
scan). Readability example — trouser point 16 x-expression:

- before: `x16` (a parameter defined elsewhere as `x5 + round((0 - x5) / 4, unitStep)`)
- after: `point("5").x + round((0 - point("5").x) / 4, unitStep)`

The construction now reads directly in the point it belongs to.

## The ops-golden correction (user-approved)

Strict golden equality under op expansion surfaced a latent v1 marking
error: the neckline-family ops re-anchor `Front Dart Mid` to the new
neckline geometry, but the inherited drill-hole computation used static
base-draft algebra — the encoded drill position sits **1.52 mm off the
op-produced garment's actual fold line**. With point references the drill
tracks the real fold: perpendicular distance 0.000045 mm, exactly
`drillFromTip` (12.000 mm) along the fold. The user approved correcting the
goldens; six positions updated (`neckline`, `neckline-clamped`,
`bodice-compose` in both size profiles), every other position in both
fixtures byte-identical. Documented in `data/golden/README.md`.

## Cycle detection (implementation step 4)

`point()`/`len()` dependency-cycle validation is exercised and passing in
`kernel_behavior.rs`: `dependency_cycles_fail_cleanly`,
`len_cycle_is_dependency_tracked`,
`validation_detects_structural_cycles_even_when_lazy_evaluation_would_not`,
`coordinate_level_dependencies_do_not_create_false_cycles`, and
`len_depends_on_every_catmull_rom_through_point_for_cycle_detection`.
