# N9 accurate drape kernel evidence

Synthetic-data evidence for issue #27. The size12 and large24 profiles are
fixture measurements, not personal measurements. Full drape responses,
requests, and inspectable OBJ geometry are generated under
`target/drape-evidence/` and intentionally not committed because they are
large. The committed files here are the compact metrics needed to review the
contract.

## What was measured

`native-summary.json` records final equilibrium metrics for canonical bodice
and skirt at both synthetic profiles: step counts, simulated seconds, native
and wasm wall-clock times, vertex/triangle/constraint counts, initial and
final penetration, stitch separation, strain distribution, closure alignment,
and the solver settings used. All four cases reach documented equilibrium
(rest velocity - the speed below which all but the fastest 1% of particles move since #73 - below 2 mm/s for 60 consecutive substeps) with
zero penetrating vertices, in 8.6-13.6 seconds native wall time and
11.8-18.7 seconds wasm wall time - far inside the ten-minute budget.

Headline numbers at the default 25 mm mesh density:

| case | steps | native wall | final penetration | stitch p95 | strain p95 |
|---|---|---|---|---|---|
| bodice:size12 | 714 | 8.6 s | 0 vertices | 1.74 mm | 2.5% |
| bodice:large24 | 744 | 13.6 s | 0 vertices | 1.06 mm | 2.3% |
| skirt:size12 | 662 | 9.0 s | 0 vertices | 0.91 mm | 2.2% |
| skirt:large24 | 634 | 11.4 s | 0 vertices | 0.63 mm | 1.7% |

Skirts wedge at the waist/hip transition (waistline ring z -10..+4 mm) as a
closed hoop resting on the form flare; bodices hang from the shoulders.
Maximum stitch separation is larger than p95 because localized high-load
points (armhole/shoulder on bodices) carry the most tension; this is reported
honestly rather than hidden.

`native-wasm-parity.json` compares native and wasm32 responses numerically at
a 1e-3 mm tolerance. Every compared numeric value was within tolerance across
roughly 21k-30k comparisons per case; the largest raw delta was 5.8e-10 mm,
and equilibrium step counts were identical on both targets.

`resolution-sensitivity.json` compares skirt:size12 at 25 mm and 12.5 mm
target edge lengths. Both densities reach zero-penetration equilibrium; cost
grows about 6x for 3.6x vertices. The fine mesh wedges lower on the form
(waistline z -94..-74 mm versus -10..+2 mm coarse) because the coarser
contact discretization arrests the hoop earlier against the hip flare; final
shape, hang symmetry, and fold distribution are otherwise qualitatively
consistent. This is resolution-sensitivity evidence and calibration input
for N12, not a mesh-independence equality claim.

## Solver findings that shaped the defaults

- Small-steps XPBD: at 240 Hz the larger garments never develop contact
  friction fast enough and slide off the form no matter how long the
  simulation runs (verified at 30 simulated seconds). At 480 Hz with 32
  iterations all four cases converge in 1.3-1.6 simulated seconds. Substeps
  beat iterations at equal cost, matching published XPBD guidance.
- Textile-realistic damping (30 inverse seconds exponential) is required.
  Low damping leaves the system perpetually agitated at 10-250 mm/s and
  static friction never engages; real textiles dissipate energy fast.
- Mirror-centre closure constraints are the documented dressing analogue of
  zippers/buttons. Canonical schema-v0 garments carry no closure data and
  mirror pairs leave centre edges open, so an unsupported open hoop
  physically cannot stay on the form. The closure mode is configurable,
  echoed in diagnostics, and participates in cache identity.
- Maximum ratio strain is dominated by degenerate sub-millimetre rest edges
  (dart/boundary chains) whose absolute elongation is small, so diagnostics
  report absolute excess in millimetres alongside ratios. Bulk fabric strain
  is 1.7-2.5% at p95, consistent with an inextensible woven-like material.

## Honest limitations carried in diagnostics

- Self-collision is disabled in this first accurate slice; cloth can pass
  through itself where panels overlap. Tracked in issue #33.
- XPBD compliance values are discrete behavioral parameters, not calibrated
  continuum fabric moduli. Results are physically constrained simulation,
  not calibrated physical fabric measurement.
- Directional material behavior is limited to direction-scaled edge stretch
  (warp/weft); hinge bending is isotropic scalar XPBD because the solver
  exposes no directional hinge scaling. Tracked in issue #32.
- Friction contact anchors are solver-internal and not serialized, so a
  resumed run can diverge slightly from an uninterrupted run once contact
  friction engages; bounded divergence is verified at 5 mm tolerance after
  400 steps, and resume chains are themselves bit-deterministic.
- The N7 depth-squash fix in form.rs regenerates the four N7 preview golden
  fixtures; the corrected sections are rounder and placement clearances are
  positive everywhere.
