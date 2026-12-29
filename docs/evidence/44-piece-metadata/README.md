# Evidence — #44 schema-vNext piece metadata

Browser evidence captured against the local dev server with the schema-vNext
demo pattern (`data/patterns/samples/vnext-demo.json`) loaded through the
project autosave envelope. All content is synthetic demo geometry — no real
measurements exist in this project.

## Captures

### `01-board-vnext-demo.png`

The demo pattern ("vNext metadata demo", visible in the title bar) rendered on
the drafting board. Visible vNext behavior:

- **Cut-on-fold (feature 3)**: the fold edge (left, `fold top` → `fold
  bottom`) carries **no seam allowance**, while the top, right, and bottom
  edges all show the dashed allowance line. The zero-allowance rule derives
  from `fold_edge` alone — no manual exclusion.
- **Richer notch geometry (feature 1)**: the waist notch on the right edge
  renders with the per-notch depth/width declared in the pattern.
- **Reverse traversal (feature 5)**: the right boundary edge is an entity
  reference with `reverse: true` — the boundary closes correctly, proving
  traversal direction is honored.

### `02-print-panel.png` + `vnext-print.pdf`

A real print PDF downloaded through the browser download path (8 pages, 2×4
A4 tiles). Content extracted from the PDF content streams proves:

- **Piece labels (feature 4)**: the templated text
  `Demo back — cut 1 · size 12 · 2026-12-29` appears — piece name, cut
  quantity, size templating, and the print date supplied by the client at
  generation time.
- **Fold print marking (feature 3)**: the text `fold` appears on the fold
  edge notation.
- **Internal construction/marking paths (feature 2)**: the content streams
  carry the dash array `[4 2 1 2] 0 d` — the `dashdot` stroke style — distinct
  from the seam allowance dash `[4 3] 0 d`, proving internal marking lines
  render in their own print style.
- Point labels (`waist notch`, `pocket top left`, `grain top`, …) and tiling
  metadata (`100 mm` calibration, `2 x 4 tiles | 10 mm overlap`) confirm the
  production print path is intact.

## Kernel evidence

`data/golden/vnext-print.json` is the checked-in golden print output for the
same demo pattern (`rust/crates/pattern-kernel/tests/piece_metadata_print_golden.rs`):
39 primitives, three v-notches each carrying its own per-notch depth/width,
label text `Demo back — cut 1 · size 12 · 2026-06-10` (deterministic fixed
print date in the test), and `dashdot`/`marking` styles present. The print
packing test proves piece labels do not overlap other pieces.

## Regression and negative-case coverage

`rust/crates/pattern-kernel/tests/piece_metadata_vnext.rs` (20 tests):

- v0 round-trip losslessness — canonical v0 fixtures serialize identically
  with all additive defaults (migration-proof).
- Reverse traversal honored in boundary evaluation; reverse on inline spans
  rejected.
- Fold edge produces zero allowance on that edge only; fold edge not on the
  boundary is a controlled error.
- Internal paths referencing unknown or non-piece entities are controlled
  errors; all four path styles validate.
- Non-finite/negative notch geometry rejected; valid per-notch geometry
  accepted.
- Label template length bounded; unterminated templates rejected.
