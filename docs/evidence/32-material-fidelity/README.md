# #32 Material fidelity and fabric presets — evidence

All measurements here are synthetic. No commercial fabric data, no real
personal measurements, and no external parameter tables appear anywhere in
this evidence. Preset values are representative of published
textile-test-instrument response classes (KES/FAST-style strip tensile and
pure-bending measurement traditions) as qualitative ordering references —
not reproductions or certifications of any specific commercial fabric.

## Validation target honesty (bullet 9a)

Peer-reviewed validation of industry-leading commercial garment simulation
reports roughly 6% average agreement (8% standard deviation) between
simulated and physically measured garment deformation in dynamic tests.
Daisy does not claim better agreement than this class of result without its
own validation evidence. Dynamic wear-zone behavior is explicitly a
different regime from the static drape served here. This statement also
lives in `rust/crates/pattern-kernel/src/material.rs` module documentation
so it travels with the implementation.

## Swatch metrics (bullets 4, 5, 6, 7)

Machine-readable golden: `data/golden/material-swatch.json`, regenerated
deterministically with
`DAISY_GOLDEN_UPDATE=1 cargo test -p pattern-kernel --test material_golden -- --include-ignored`.
Content per preset family: full material settings (multi-point
force-elongation curves per direction, bending numbers, damping, friction,
density, thickness), provenance documentation, tensile response at three
grain angles with per-force-level curve-to-solver mapping error, cantilever
bending deflection at two grain angles, and settling behavior, plus the
solver-approximation disclosures. Each tensile fixture also records an
explicit axis diagnostic (rest-plane warp axis direction and the governing
curve) and the spatial strain distribution across every mesh edge at
equilibrium under the highest applied load (min/mean/max), satisfying the
golden-fixture axis-diagnostic and strain-distribution requirements.

Headline measurements at the golden fixture conditions (150 x 75 mm strip,
15 mm spacing, 150 iterations, gravity scale 4):

| preset      | tensile strain 0/45/90 deg        | bending tip 0/90 deg (mm) | settling steps |
|-------------|-----------------------------------|---------------------------|----------------|
| crispWoven  | 0.00084 / 0.00086 / 0.00084       | 5.3 / 8.1                 | 321            |
| fluidWoven  | 0.00084 / 0.00086 / 0.00084       | 16.2 / 22.4               | 325            |
| heavyWoven  | 0.00084 / 0.00087 / 0.00085       | 1.7 / 2.4                 | 319            |
| stretchKnit | 0.00085 / 0.00119 / 0.00110       | 32.1 / 39.9               | 385            |

Reading the table honestly:

- Bending is strongly differentiated, correctly ordered (heavy firmest,
  knit softest), and direction-dependent in every family (weft-direction
  bending softer, as configured).
- Directional tensile control is demonstrated by the knit: bias softest,
  weft intermediate, warp firmest, matching the configured curve ordering.
- Woven tensile responses sit at the solver convergence floor under their
  own weight: real woven stiffness at these small loads exceeds what the
  discrete solver resolves. This is a documented limitation, visible in the
  per-level mapping errors in the golden, not hidden.
- The curve-to-solver mapping error is reported per force level in the
  golden fixture. XPBD constraints are linear, so the multi-point curves
  are secant-fitted over the working strain range (0-5%) and the harness
  measures the residual error across the range rather than at one point.

## Calibration findings that shaped the implementation

1. XPBD edge constraint convergence dominates low-load tensile response at
   low iteration counts: measured strain dropped 16x (0.019 to 0.001) when
   iterations rose from 30 to 200. Swatch evidence uses 150-200 iterations;
   the residual floor is documented in mapping errors.
2. Raw XPBD bending compliance is inert across six orders of magnitude
   (1e-8 to 1e-2): inverse-mass-weighted hinge gradient terms of order 1e9
   swamp any physically plausible compliance. Directional bending was
   therefore implemented as dimensionless bending numbers normalized by
   rest-mesh hinge statistics, which restores material control. Bending
   calibration remains resolution-sensitive; evidence is measured at fixed
   documented spacing.
3. A single pinned edge row acts as a free hinge line: the cantilever
   rotates rigidly about it without bending any hinge, making the test
   insensitive to bending entirely (100 mm collapse at every compliance).
   The harness clamps two columns.
4. Mass conservation is resolution-independent within measurement exactness:
   0.002200 kg at 25, 12.5, and 6.25 mm spacing for the reference strip.

## Native/wasm32 parity (bullet 11)

`clients/web/scripts/compare-swatch-wasm.mjs` runs one fixed swatch work
request (stretchKnit, 45 degree grain, two gravity levels) through the
native kernel binary and the wasm32 browser target. Result: 8 comparisons,
0 beyond tolerance, worst relative delta 9.964e-11 (documented tolerance
1e-9 absolute-relative blended). Machine-readable output:
`target/swatch-parity.json` (regenerable; not committed).

## Dependency and license notes (bullet 17)

No new dependencies were added for this phase. The material model, curve
mapping, swatch harness, and normalization are independent implementations
written for Daisy against the documented public API of rapier-cloth-core
0.4.0 (MIT/Apache-2.0). No external parameter tables or implementation
code were copied.

## Canonical garment regression (bullet 12)

`tests/drape_material.rs`: the canonical skirt drapes with preset and
explicit materials without breaking equilibrium, stitch, collision,
cancellation, determinism (bit-exact repeated runs), resume chains, or
cache behavior; cache identity changes when the material changes and is
stable when it does not. Mirrored instances transform directional behavior
correctly (bias reflection regression test).

## Nonlinear strain limiting decision (bullet 10)

Rejected for the selected solver with concrete evidence, echoed in every
drape diagnostic (`strainLimitingNote`): XPBD edge compliance is constant
per edge and baked into the immutable Arc-shared mesh at construction, and
the only position override (`set_positions`) zeroes velocities and clears
contact history, so a kernel-side projection pass cannot limit strain
without corrupting solver dynamics. Fabric tensile nonlinearity is
represented as data (the multi-point curves); the linear mapping error is
measured and reported rather than hidden.
