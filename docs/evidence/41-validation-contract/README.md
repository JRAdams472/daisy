# Issue #41 evidence — seam-allowance and piece validation contract

All data is canonical/synthetic pattern geometry — no personal measurement
data. Captured 2026-04-25 on the issue branch.

## Vertex-notch orientation (contract §8.5)

`notch-frames-main.txt` / `notch-frames-branch.txt` — kernel probe output of
every canonical notch frame (position, tangent angle, inward angle) before
and after the contract change, produced by
`rust/crates/pattern-kernel/src/bin/notch_evidence.rs` against `main` (via a
temporary worktree) and the issue branch respectively.

Comparison summary:

| notch | kind | tangent main | tangent branch | position changed |
|---|---|---|---|---|
| skirt-back / Back Hip Notch | edge-interior | -90.00 | -90.00 | no |
| skirt-front / Front Hip Notch | edge-interior | -90.00 | -90.00 | no |
| bodice-back / 16 | curve-interior | -92.32 | -92.32 | no |
| bodice-front / 31 | curve-interior | -98.22 | -98.22 | no |
| trouser-front / 13 | edge-interior | -86.91 | -86.91 | no |
| trouser-back / 27 | edge-interior | -86.83 | -86.83 | no |
| bodice-back / 32 | **vertex** | -90.00 | **135.00** | no |
| bodice-front / 32 | **vertex** | -90.00 | **45.00** | no |
| trouser-front / 15 | **vertex** | 85.67 | **176.83** | no |
| trouser-back / 29 | **vertex** | 82.98 | **175.49** | no |

Exactly the four vertex notches changed orientation; every edge-interior and
curve-interior notch is bit-identical, and no notch position moved. The
pre-change orientations depended on boundary edge declaration order (first
match wins); the contract orientations are the angle bisector of the
incident tangents, independent of authoring order.

`vertex-notch-orientation-comparison.png` — schematic illustration of the
orientation change at the trouser-front hem corner.

## Validation behavior (executable evidence)

- `rust/crates/pattern-kernel/tests/seam_validation_contract.rs` — 14
  regression tests, one per contract clause: negative/NaN/infinite
  allowances rejected naming the piece; zero allowance valid; tiny positive
  allowances pass through; bowtie and figure-eight boundaries rejected
  naming the piece; dart-slit touching and collinear overlap permitted;
  canonical garments validate clean; vertex-notch bisector independent of
  edge order; degenerate reversal fallback; miter-limit boundary
  determinism; notch frames independent of allowance width; corner-region
  hook within 1.0 mm tolerated; interior crossing rejected even when narrow.
- `clients/web/src/kernel/wasm-integration.test.ts` — validation errors
  cross the wasm boundary as controlled error strings naming the piece
  (no panic, no trap), for both self-intersection and negative allowances.
- During development the detector organically caught two real fixtures: a
  self-intersecting dart-slit test fixture (slit tip extending past the
  piece bottom) and the flatCollar op corner hook — both documented in the
  PR, the latter filed as follow-up #49.

## flatCollar corner finding

The op-generated collar boundary self-intersects within 0.43 mm of the CB
corner because per-sample centroid-side tests choose inconsistent outer
offset directions near the corner. The corner-touching tolerance (§8.2,
crossings within 1.0 mm of a boundary vertex classify as touching) covers
it — specified on production-scale grounds independent of this case — and
the underlying construction defect is tracked as follow-up issue #49.
