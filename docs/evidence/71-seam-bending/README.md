# #71 â€” Cross-piece seam bending continuity: evidence

## Defect

Stitched seams (side seams, shoulders) join pieces that share no mesh
topology. Bending hinges are derived from mesh topology alone, so every
stitch line folded with zero resistance and buckled into sharp creases/fins
at equilibrium â€” visible as pointy seams in the accurate bodice drape
(shoulder fold angle min 30 deg, side seam min 77 deg at baseline; 180 deg
is smooth continuation).

## Mechanism evaluation arc (canonical bodice, 25 mm mesh, default fabric)

Cross-seam fold angle measured between the pieces' interior directions
perpendicular to the seam tangent. Stitch separation p95/max in mm; steps
to equilibrium.

| configuration | shoulder min | side seam min | closure p95 | steps |
|---|---|---|---|---|
| baseline (no continuity) | 30 deg | 77 deg | 2.53 | 721 |
| distance braces, hard | 107 deg | 112 deg | 4.24 | 1139 |
| distance braces, compliance 1e-2 | 88 deg | 102 deg | 6.04 | 811 |
| hinges, full projection | 114 deg | 137 deg | 8.65 | 1709 |
| hinges, stiffness_scale 0.1 | bit-identical to full projection | | | |
| hinges, stiffness_scale 1e-4 | bit-identical â€” vestigial | | | |
| hinges, projection fraction 0.1, no deadzone | 47 deg | 90 deg | 2.77 | 1210 |
| hinges, fraction 0.3, no deadzone | 62 deg | 110 deg | 4.54 | - |
| hinges, fraction 0.5, deadzone 30 deg | 62 deg | 106 deg | 4.28 | 1391 |

## Skirt regression constraint

The canonical skirt validation contract requires stitch separation p95
under 3.0 mm. The bodice-tuned configurations failed it: skirt side-seam
curvature at the hip is sharp enough locally to exceed the deadzone, so
hinges stayed active at equilibrium and held stitches open. Stronger hinge
configs also displaced the whole garment (waistband vertices slipping
40-50 mm below the waist reference, vs 3-12 mm when hinges are softened).

| fraction / deadzone | skirt stitch p95 / max | waistband z | verdict |
|---|---|---|---|
| 0.5 / 30 deg | 4.00 / 4.29 | -50..-41 | fails contract, garment displaced |
| 0.3 / 30 deg | 3.07 / 3.86 | -14..-4 | marginal fail |
| 0.15 / 30 deg | 2.05 / 2.92 | -12..-3 | passes with margin |
| 0.5 / 45 deg | 3.27 / 3.61 | -14..-4 | fails contract |
| 0.3 / 45 deg | 2.52 / 3.30 | -12..-3 | passes |

## Final calibration: fraction 0.3, deadzone 45 deg

Both passing candidates were re-measured on the bodice. Counterintuitively
the weaker configurations correct bodice creases *better* than the strong
ones â€” strong hinges distort the whole garment fit, and the distortion
itself re-creases the shoulders:

| config | bodice shoulder worst | bodice side-seam worst | skirt p95 |
|---|---|---|---|
| 0.15 / 30 deg | 83.6 deg | 101.7 deg | 2.05 |
| **0.3 / 45 deg (chosen)** | **94.7 deg** | **107.5 deg** | **2.52** |

Pre-fix baseline was 30 deg at the shoulder and 77 deg at the side seam.
The chosen configuration roughly triples the minimum fold angle everywhere
while keeping the skirt closure contract comfortably.

## Findings

1. **Distance-constraint braces are the wrong primitive.** Seam vertices
   lie on the seam's fold axis, so seam-to-interior braces are insensitive
   to folding. Interior-to-interior braces are fold-sensitive but cannot
   distinguish sharp creasing from smooth body curvature: both compress
   cross-seam distances. Measured compression at equilibrium was 2-6 mm
   even with smooth folds, and the residual push-apart fought closure.
2. **Dihedral hinges are the correct primitive** â€” they resist angle
   deviation only, so gentle curvature passes while creases are corrected.
   Full-projection hinges corrected creases completely but rigidly
   flattened the seam against required body curvature, holding stitches
   8.7 mm open.
3. **XPBD compliance is vestigial for bending at cloth-like inverse
   masses.** Stiffness scaling across four orders of magnitude produced
   bit-identical results: the compliance term is negligible against the
   gradient-weighted denominator, so hinges project fully regardless.
4. **Projection-fraction softening is the working lever**, but it is a
   force-balance shift, not a force reduction: at equilibrium an active
   hinge still sits at its deadzone boundary. The fraction decides how
   much positional ground stitches cede to hinges in the projection
   sequence.
5. **The angular deadzone is what preserves garment fit.** Body curvature
   spreads over many segments as small per-hinge angles; creases
   concentrate large angles in single hinges. 45 deg passes conforming
   curvature untouched and still corrects every real crease (measured
   creases are 60-150 deg). Dart stitch sets are deliberately excluded:
   dart lines are structural shaping that must curve with the bust, so
   pressed-flat memory there is wrong on principle.
6. **Stronger is worse, not just unnecessary.** Over-active hinges do not
   merely hold stitches open â€” the unclosed seam gaps displace the whole
   garment on the form, and the displaced fit re-introduces creasing at
   the shoulder. The correct calibration is the weakest hinge that still
   collapses sharp creases.

## Solver absorption

The published rapier-cloth-core 0.4.0 API forecloses every in-kernel path
(positions immutable externally, no hinge injection, uniform stitch
compliance). With user approval the crate was absorbed into
`rust/vendor/rapier-cloth-core` (MIT attribution retained) and extended:

- `ClothMesh::add_hinges` â€” explicit validated hinges beyond topology
- `Hinge::projection_scale` â€” optional per-hinge correction fraction
- `Hinge::deadzone` â€” optional angular deadzone with lambda reset inside
- (`Stitch::compliance` â€” per-stitch compliance override, from the earlier
  brace iteration; retained as solver API surface)

## Composition with self-collision (the hinge x SC investigation)

The validation tier surfaced a composition failure: with self-collision
enabled, hinge-bearing runs terminated hard at mid-settle — "initial
self-intersection between triangles" — at both candidate calibrations. The
investigation ran seven measured experiments:

1. **Bisect**: disabling cross-seam hinge generation passes the fixture
   cleanly — hinges are the cause; the vendored solver strip is exonerated.
2. **Instrumented failure geometry**: the intersecting triangles are
   cross-seam hinge vertices, confirmed by deadzone tagging.
3. **Rate-cap invariance**: a per-iteration angular correction cap produced
   BIT-IDENTICAL dynamics across a 10x range — hinge corrections never
   exceed even 0.01 rad/iteration, so fast tunneling is ruled out. The
   mechanism is slow pressure-driven penetration: hinge corrections persist
   against contact pressure, rotating vertices tangentially along the
   contact surface until they slip past the discrete margin. Each motion is
   small and surface-parallel, so even continuous certification cannot
   catch it (no crossing chord exists until the slip completes).
4. **Continuous self-collision impractical**: enabling it replaces the
   failure with a CandidatePairs budget explosion (2M+ pairs) — garment-scale
   draping is exactly why #33 chose discrete contacts.
5. **Contact-aware suppression fixes correctness**: hinge corrections
   skipping vertices in cloth-cloth contact (physically motivated — bending
   never overcomes contact pressure in real cloth) eliminated every illegal
   intersecting state. No run ever terminated in a bad state again.
6. **But convergence blocks**: the protected run declines to 1.6 mm/s —
   inside the 2.0 gate — then suffers episodic re-excitation bursts of
   100-200 mm/s. These are quasi-static avalanche events in the self-contact
   separation pass: stress accumulates, friction holds, slips release in
   bursts. Sticky suppression (96-iteration memory) lengthened the quiet
   windows but did not prevent re-excitation.
7. **Budget exhaustion confirmed**: 3000-5000 step budgets do not converge;
   the avalanche episodes are recurrent, not transient.

Conclusion: the composition failure is research-grade quasi-statics
(separation choreography and friction treatment under self-contact), not a
solver defect with a bounded fix. The shipped composition boundary: when
`fabric.self_collision` is enabled, cross-seam hinge generation is skipped
and the diagnostics note says so with the follow-up reference. The #33
self-collision equilibrium guarantee is preserved exactly as validated;
the hinge feature is fully active in the default configuration — the only
user-reachable one, since self-collision has no user-facing toggle (#65).
The residue — convergence of hinge-bearing drapes under self-collision —
is tracked in its follow-up issue with this chapter as the mechanism brief,
including the suppression implementation as a validated starting point for
correctness.

## Validation

- `stitch_lines_show_no_sharp_crease_at_equilibrium` (tests/drape.rs) â€”
  regression coverage measuring per-segment seam fold angles at
  equilibrium; thresholds sit decisively between the pre-fix measurements
  (30/77 deg) and post-fix (94.7/107.5 deg).
- Canonical skirt validation case passes: separation p95 2.52 mm (< 3.0),
  zero penetration, equilibrium in ~680 steps.
- Bodice equilibrium in ~1400 steps at 25 mm mesh; mirror-centre ridge
  regression coverage passes unchanged.
- Cache key bumped to `drape-v3` (behavior change with no settings change,
  per the #58 precedent).
