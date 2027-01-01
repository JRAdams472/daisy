# N10 dual-mode 3D client evidence

Browser captures are produced by `clients/web/scripts/capture-n10-evidence.mjs`
against the Vite dev server (`npm run dev`), using headless Chrome over CDP.
All data is synthetic: the canonical skirt block with default body
measurements; no personal measurements or user content appear in any capture.

## Captures

- `01-board-2d-regression.png` - the 2D drafting board unchanged with the
  view toggle present; pattern pieces, grainlines, notches, labels render.
- `02-fast-preview.png` - fast geometric preview: pieces wrapped on the
  translucent dress form with the mandatory "Approximate geometric preview -
  not a physical fit validation" label.
- `03-accurate-in-progress.png` - accurate drape mid-run: progress bar, stage
  and step readout, Cancel control; the drafting UI remains interactive
  because the solver runs in a web worker.
- `04-accurate-complete-diagnostics.png` - equilibrium result with the
  diagnostics surface: solver steps, simulated seconds, runtime, cache
  miss/hit, penetration, stitch separation, strain, self-collision
  disclosure, fabric provenance.
- `05-accurate-cache-hit.png` - repeat action served from the deterministic
  in-memory cache without solver work.
- `06-stale-invalidation.png` - after a pattern edit the accurate result is
  discarded and the panel returns to the fast preview state.
- `07-accurate-cancelled.png` - cancellation state with Retry available.
- `08-fast-preview-skirt-large24.png` - fast preview regenerated through the
  real measurement-editing flow at the synthetic large24 fixture values
  (waist 112 cm, hip 134 cm): the form and garment visibly re-wrap at the
  new measurements.
- `09-fast-preview-bodice.png` - fast preview for the canonical bodice block
  at synthetic size12 defaults, loaded through the starter-pattern flow:
  front/back pieces wrapped on the torso form with bust shaping visible.
- `10-accurate-complete-bodice.png` - accurate-mode evidence for the bodice:
  equilibrium reached at 711 steps (1.48 s simulated) in 9.0 s wall time,
  zero penetration, diagnostics disclosure open. Together with captures
  03/04 this satisfies the accurate-mode evidence for both canonical
  garments.
- `11-sc-toggle-caveat.png` - the self-collision control (#65) enabled in
  the toolbar with the thickness-envelope caveat visible: the control pairs
  the toggle with the validated 1.0 mm contact thickness and states the
  0.4-1.2 mm viable envelope rather than failing silently at the 2 mm legacy
  default.
- `12-sc-accurate-diagnostics.png` - accurate drape with self-collision
  enabled: equilibrium reached at 656 steps in 22.0 s wall time, with the
  activation/crossing diagnostics surface - activation at step 600, zero
  crossing pairs at activation/after repair/in the final mesh, 54
  overlapping pairs unwound by the separation pass (deepest overlap
  0.61 mm). Browser evidence that the #73 equilibrium work makes
  self-collision viable interactively.
- `capture-log.json` - machine-readable state transitions, diagnostics text,
  and keyboard-accessibility contract checks recorded during the same run.

## Runtime measurements (this machine, synthetic size-12 skirt)

- Fast preview generation: synchronous, tens of milliseconds (N8 wasm
  benchmarks: slowest mean 20.53 ms).
- Accurate drape at the N9-validated mesh resolution (25 mm target edge):
  equilibrium at 662 steps in 12.1 s wall time in the browser worker,
  matching the N9 wasm evidence (11.8-12.4 s) within noise.
- Batch sizes of 60/120/240 steps all reach equilibrium at exactly step 662;
  batch size changes progress cadence and cancellation latency, not results.
- Cancellation takes effect within one batch (bounded, documented latency).

## Bundle composition (production `vite build`)

| asset | minified | gzip | loaded |
| --- | --- | --- | --- |
| index (initial chunk, N10) | 801.91 kB | 290.07 kB | initial |
| index (initial chunk, main baseline) | 780.08 kB | 282.80 kB | initial |
| **N10 delta on initial chunk** | **+21.8 kB** | **+7.3 kB** | |
| three.module + three.core + OrbitControls | ~749 kB | ~191 kB | lazy, only when the 3D tab is opened |
| drapeWorker | 3.38 kB | - | lazy, only when accurate drape is started |
| pattern_kernel_bg.wasm | 1502.52 kB | 573.22 kB | unchanged shared kernel asset |

The pre-existing >500 kB initial-chunk warning is issue #16 and predates
N10; this phase adds only the thin state machine and panel code to the
initial chunk while the heavy rendering dependency is fully lazy. The wasm
kernel is not duplicated into any chunk (single shared asset).

## Mesh resolution rationale

The accurate drape defaults to the 25 mm target edge length validated
end-to-end by the N9 evidence rather than the 15 mm cloth-mesh default.
Measured on this machine at 15 mm the same case needed 1428 steps and ~70 s;
at 25 mm it matches the validated 662 steps and ~12 s. The resolution is
part of cache identity, so a future user-facing resolution control is
compatible with the cache contract.
