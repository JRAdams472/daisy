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

- `form.rs`: deterministic measurement-driven dress form, millimetres,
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

No schema change was needed to infer the prototype seams. Ops were not used.
The server and browser UI were untouched.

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

## Seam-coincidence results

Distances are between corresponding sampled vertices on mated seam edges.
Side seams are exact because both mates are projected through the same
piece-width distribution. The small non-zero values below are floating-point
roundoff at 1e-14 mm scale.

| Garment/profile | Seam | Mean | Max | Result |
|---|---:|---:|---:|---|
| bodice size12 | side | ~0 mm | ~0 mm | pass |
| bodice size12 | shoulder | 66.69 mm | 78.87 mm | **fail** |
| bodice large24 | side | ~0 mm | ~0 mm | pass |
| bodice large24 | shoulder | 94.98 mm | 111.75 mm | **fail** |
| skirt size12 | side | ~0 mm | ~0 mm | pass |
| skirt large24 | side | ~0 mm | ~0 mm | pass |

Success threshold from the megaplan: 5 mm mean / 15 mm max for mated
side/shoulder seams.

## Performance

wasm32 release timing through `performPreviewWork`, including JSON response
serialization at the existing kernel boundary:

| Garment/profile | Mean | Max | Result |
|---|---:|---:|---|
| bodice size12 | 35.35 ms | 40.11 ms | pass |
| bodice large24 | 37.10 ms | 42.46 ms | pass |
| skirt size12 | 32.76 ms | 36.55 ms | pass |
| skirt large24 | 34.66 ms | 37.85 ms | pass |

Success threshold: under 50 ms per garment in wasm32.

## Visual assessment

The skirt reads as a skirt on a form in both profiles. Its waist/hip shaping,
mirrored panels, and side-seam closure are visible. The lower form is crude,
but the garment surface itself is continuous and non-degenerate.

The bodice reads as a torso-shaped garment at a distance, but the shoulder
and upper-neck region is visibly fragmented. Back and front shoulder fabric
do not meet correctly, and the coarse prototype tessellation makes the defect
more obvious. There is no widespread mesh inversion or gross self-intersection
in the rendered evidence; the visible defect is primarily assembly/wrapping
error rather than renderer noise. Final visual judgement remains with the user,
as required by the megaplan.

## Go/no-go finding

**No-go for productionizing the unmodified simple projection model.**

The spike validates several important assumptions:

- Existing roles are sufficient to find canonical back/front pieces and the
  relevant side/shoulder seams. No schema amendment is indicated by this spike.
- Projection through a shared garment-width model makes side seams coincide by
  construction, including dart-influenced skirt widths.
- A retessellatable mesh plus first-class `GarmentTopology` can be emitted
  without solver iteration.
- wasm32 performance has ample headroom even with JSON serialization included.

It also falsifies one crucial assumption: horizontal flat-pattern coordinates
are not a sufficient crosswise surface coordinate around the shoulder once a
dart intersects the shoulder/neck region. The front bodice dart opens into the
shoulder boundary; proportional width compression does not model the rotation
and relocation caused by closing that dart. The result is a persistent
66 to 112 mm shoulder mismatch, far outside the success threshold.

## Recommended megaplan revision before N7

Do not file the originally sketched N7 production-kernel issue unchanged.
Revise N7 to solve the dart-aware wrapping problem first:

1. Model dart closure as a deterministic geometric transformation or as a
   constrained crosswise coordinate field, rather than only subtracting dart
   width proportionally.
2. Re-evaluate shoulder coincidence after that transform. If it still fails,
   scope a small deterministic seam-alignment pass; do not introduce iterative
   cloth physics for this purpose.
3. Keep the `GarmentTopology` artifact and retessellatable parameterization;
   the spike shows both are practical.
4. Preserve the no-schema-change constraint unless dart-aware wrapping exposes
   genuinely missing metadata. Current evidence points to a geometry problem,
   not missing roles.
5. Treat the form itself as a prototype: neckline, shoulder slope, armscye,
   bust depth asymmetry, and lower-torso shape need production specification
   before N7 acceptance metrics are written.
