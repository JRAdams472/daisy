# S1 3D-preview research spike

Date: 2026-12-26
Branch: `s1-3d-preview-spike`
Status: prototype evidence only; this PR is intentionally not a merge candidate.

All measurements are synthetic standard test values. No personal measurements or user project content appears in these artifacts.

## Question

Does role-inferred assembly with projection wrapping produce a plausible,
non-degenerate garment preview for the canonical bodice and skirt at size 12
and the sizeIndex-24 large profile?

## What was built

The prototype keeps all geometry in `pattern-kernel`, conforming to the
one-kernel/two-targets commitment:

- `form.rs`: deterministic measurement-driven dress form in millimetres, with
  cross-sections interpolated between lower form, hip, waist, bust, shoulder,
  and neck levels.
- `assemble.rs`: role-inferred back/front classification, side-seam and
  shoulder extraction, dart-intake measurement, flat seam polylines, and
  arc-length seam sampling.
- `wrap.rs`: projection wrapping around scaled form sections, mirrored
  left/right piece instances, retessellatable grid parameterization,
  triangulated meshes, `GarmentTopology` vertex correspondence, width-model
  diagnostics, and OBJ serialization.
- `src/bin/preview_spike.rs`: offline artifact generator for the two canonical
  garments and two synthetic profiles.
- `tools/render_preview_spike.py`: offline orthographic evidence renderer.
- `tools/benchmark-preview-wasm.mjs`: wasm32 boundary timing harness.

The first iteration scaled each row proportionally after subtracting dart
intake. The follow-up iteration made the crosswise coordinate dart-aware:
intake is removed at its measured position along the row, so fabric outside a
dart shifts by that dart's width instead of absorbing the intake across the
whole piece. The front bodice shoulder dart intake is recovered correctly even though
one intake leg is authored tip-to-root for boundary-chain ordering.

A deterministic shoulder-alignment pass was then added as a diagnostic probe.
It moves corresponding back and front shoulder samples halfway toward their
midpoints and blends that displacement into nearby surface rows with cosine
falloff over a 140 mm radius. This pass is useful for inspecting the residual
mismatch, but exact post-alignment seam distances are not independent evidence
that the underlying projection is correct.

No server or browser UI code was changed.

## Evidence

Each image contains front, side, and back orthographic views:

- [Bodice, size 12](bodice-size12.png)
- [Bodice, large sizeIndex-24 profile](bodice-large24.png)
- [Skirt, size 12](skirt-size12.png)
- [Skirt, large sizeIndex-24 profile](skirt-large24.png)

Machine-readable summaries are in [`native-summary.json`](native-summary.json)
and [`wasm-timing.json`](wasm-timing.json). Full mesh JSON and OBJ files were
generated under `target/preview-spike/` for offline inspection but are not
committed; they are deterministic regeneration artifacts.

Regenerate with:

```sh
cargo run -p pattern-kernel --bin preview_spike -- target/preview-spike
python tools/render_preview_spike.py target/preview-spike target/preview-spike/renders
cd clients/web && npm run build:kernel && cd ../..
node tools/benchmark-preview-wasm.mjs target/preview-spike/wasm-timing.json
```

## Seam results

Distances are between corresponding sampled vertices on mated seam edges.
Success threshold from the megaplan: 5 mm mean / 15 mm max.

### Initial proportional dart absorption

| Garment/profile | Seam | Mean | Max | Result |
|---|---:|---:|---:|---|
| bodice size12 | side | ~0 mm | ~0 mm | pass |
| bodice size12 | shoulder | 66.69 mm | 78.87 mm | fail |
| bodice large24 | side | ~0 mm | ~0 mm | pass |
| bodice large24 | shoulder | 94.98 mm | 111.75 mm | fail |
| skirt size12 | side | ~0 mm | ~0 mm | pass |
| skirt large24 | side | ~0 mm | ~0 mm | pass |

### Dart-aware coordinate remapping

The localized closure model did not materially reduce the shoulder residual.
Before alignment, the residual implied by the displacement diagnostics is:

| Garment/profile | Shoulder residual mean | Shoulder residual max |
|---|---:|---:|
| bodice size12 | 66.43 mm | 80.22 mm |
| bodice large24 | 97.76 mm | 111.22 mm |

After the deterministic midpoint-alignment pass, all bodice side and shoulder
correspondences are numerically exact at roughly 1e-14 mm. Skirt side seams
remain numerically exact as well. The bodice result confirms that the topology
and correspondence pipeline can carry a continuous correction field. It does
not validate the correction as garment geometry, because the required per-side
movement is large: 33.22 mm mean / 40.11 mm max for size12 and 48.88 mm mean /
55.61 mm max for large24.

## Performance

wasm32 release timing through `performPreviewWork`, including JSON response
serialization at the existing kernel boundary:

| Garment/profile | Mean | Max | Result |
|---|---:|---:|---|
| bodice size12 | 42.06 ms | 47.04 ms | pass |
| bodice large24 | 40.51 ms | 48.35 ms | pass |
| skirt size12 | 31.87 ms | 37.28 ms | pass |
| skirt large24 | 37.04 ms | 41.35 ms | pass |

Success threshold: under 50 ms per garment in wasm32. The parameterization
artifact stores row widths and reconstruction metadata instead of every grid
UV coordinate. That reduced serialization cost enough to keep the bodice
inside the budget after the alignment work was added.

## Visual assessment

The skirt reads as a skirt on a form in both profiles. Its waist/hip shaping,
mirrored panels, and side-seam closure are visible. The lower form is crude,
but the garment surface itself is continuous and non-degenerate.

The bodice reads as a torso-shaped garment at a distance. The shoulder seams
now meet, but the neck and upper-shoulder region remains visibly crude, with
small fragmented edges and exposed form around the arm/neck openings. There is
no widespread mesh inversion or gross self-intersection in the rendered
evidence. Final visual judgement remains with the user, as required by the
megaplan.

## Schema finding

No JSON garment-schema amendment is needed for the work tested here. Existing
piece `dartIntakes` identify the two intake legs even when their segment
directions differ, and existing roles are sufficient to infer the canonical
back/front pieces and the side/shoulder seams.

The schema should not be amended yet. The unresolved problem is the geometric
closure model: a crosswise-only remap cannot represent the vertical rotation
caused by closing a shoulder dart. Existing `dartFolds` already provide the
fold-line input a rotational model would need. If that model proves sensitive
to an authoring convention that geometry cannot infer, the correct next step
is an explicit schema-convention decision before any metadata change.

## Go/no-go finding

No-go for productionizing the current wrapping model.

The spike validates several assumptions:

- Existing roles are sufficient for canonical piece and seam inference.
- Projection through a shared garment-width model makes side seams coincide by
  construction, including dart-influenced skirt widths.
- A retessellatable mesh plus first-class `GarmentTopology` can be emitted
  without solver iteration.
- wasm32 performance remains within budget with JSON serialization included.
- Dart metadata can be recovered robustly from the canonical schema data.

It also gives a sharper negative result than the first iteration. Localizing
dart intake in the crosswise coordinate addresses only part of the problem.
At the shoulder, closing the bodice shoulder dart changes the orientation of
the outer shoulder and armscye region; the vertical part of that motion is
missing from the current model. A midpoint alignment pass can hide the resulting
mismatch numerically, but the per-side corrections are too large to accept as
a production assembly algorithm: means of 33 to 49 mm and maxima of 40 to 56 mm.

## Revised direction for N7

Do not file the originally sketched N7 production-kernel issue unchanged. N7
should begin with a dart-closure surface model that uses the existing intake
and fold metadata to transform both crosswise and vertical coordinates. The
midpoint alignment pass may remain as a diagnostic or as a small bounded
final correction, but it needs a displacement budget and must not be allowed
to conceal a large underlying mismatch.

The form itself is also still a prototype. Neckline, shoulder slope, armscye,
bust depth asymmetry, and lower-torso shape need production specification
before final N7 acceptance metrics are written.
