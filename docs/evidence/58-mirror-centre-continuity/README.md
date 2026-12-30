# #58 — Mirror-centre continuity evidence

Before/after evidence for the mirror-centre cloth continuity fix. All data
synthetic (standard size-12 profiles); no personal measurements.

## The defect (before)

User-visible sharp vertical seams at centre front and centre back of
accurate-drape renders. Numerical pre-fix measurements (bodice:size12,
25 mm mesh, native solver at equilibrium): cloth radius at exact centre
front protruded **+14.6 to +17.1 mm** beyond flanks ±12.6° away at
bust/mid-torso/waist bands, **+5.7 to +9.8 mm** at centre back. Resolution
independence pre-fix: 12.5 mm mesh showed the same magnitudes (+15.9 to
+17.7 mm CF), proving the artifact structural rather than discretization.
Before-state browser capture: `../n10-client/10-accurate-complete-bodice.png`
(sharp vertical seam down the centre, angular paneled silhouette).

Root cause: mirrored instances were separate meshes joined only by discrete
positional closure ties. Membrane tension transmitted, but no bending hinge
could span the mirror line — the path of least bending resistance around the
hoop — so hoop ease concentrated into a sharp ridge exactly there.

## The fix

Mirror-centre closure pairs are merged into shared solver particles
(`drape.rs` combined-mesh construction). Triangles from both instances share
real edges across the centre line, bending hinges form naturally across the
junction, and the hoop is continuous cloth — the physical truth of a finished
sewn/zipped garment. Mirrored-instance rest positions are reflected through
the centre line so rest hinge angles are correct for continuous cloth
(flat continuation, not back-to-back coincidence); mirrored triangle winding
is reflection-corrected, which rapier-cloth-core's mesh-wide winding
consistency requires once edges are shared.

## After-state numerical evidence

Same measurement methodology, post-fix (native solver, equilibrium):

| band       | CF pre-fix | CF post-fix | CB pre-fix | CB post-fix |
|------------|-----------|-------------|------------|-------------|
| bust       | +14.6 mm  | +0.6 mm     | +5.7 mm    | +0.5 mm     |
| mid torso  | +17.1 mm  | -1.3 mm     | +9.8 mm    | +0.5 mm     |
| waist      | +16.7 mm  | -0.5 mm     | +6.3 mm    | +0.5 mm     |

Resolution independence post-fix (12.5 mm mesh): -0.3 to +1.7 mm across all
bands, both centre lines — the ridge does not migrate or scale with density.

Equilibrium behaviour unchanged: 721 steps post-fix vs 714 pre-fix at 25 mm.
Cloth now drapes near the body (bust CF radius 119 mm vs form radius
~116 mm, versus 152 mm pre-fix): continuity lets the garment settle onto the
form instead of tenting off it.

Regression coverage: `tests/drape.rs` `mirror_centre_lines_show_no_ridge_at_equilibrium`
— fails pre-fix ("bust front: centre-line protrusion 14.6 mm exceeds 5 mm"),
passes post-fix.

## Browser evidence (wasm client, accurate drape at equilibrium)

- `bodice-accurate-front-after.png` — front view: smooth continuous surface,
  no centre seam; compare `../n10-client/10-accurate-complete-bodice.png`
- `bodice-accurate-back-after.png` — back view, rotated: no centre seam
- `skirt-accurate-front-after.png` — skirt front: clean symmetric hang
- `skirt-accurate-back-after.png` — skirt back
- `capture-log.json` — capture metadata and diagnostics text

Equilibrium reached in-browser for both garments; penetration 0 vertices in
all captures; stitch separation p95 1.04-2.54 mm; strain p95 2.3% unchanged
from pre-fix — the hoop ease redistributes into distributed soft shape rather
than vanishing (strain diagnostics continuity) while the sharp concentration
at the centre lines is gone.

Generated with [Devin](https://devin.ai)
