# Seam-allowance and notch adversarial catalog

> Workstream 3 of the CAD modernization discovery (#31). Daisy-owned
> adversarial fixtures for production geometry, what the kernel does with
> them today, and the classification of each behavior as **intended**
> (regression-tested here), **unspecified** (needs a contract decision in a
> child issue), or **incorrect** (needs a fix contract).
> All fixtures are synthetic authored geometry; no external corpus material.

Method: each fixture was run through `compute_seam_allowance_boundary` and
the output geometry measured (probe harness: branch history,
`adversarial_probe.rs`, since replaced by the committed regression suite in
`rust/crates/pattern-kernel/tests/seam_allowance_adversarial.rs`).

## 1. Corner joins

| fixture | observed behavior | classification |
| --- | --- | --- |
| obtuse corner (170°, 120°, 90°), allowance 10 | mitered join at the angle bisector; geometry exact | **intended** — regression-covered |
| acute corner below ~39° (45°, 20°, 10°, 5°, 2°) | miter length exceeds `3 × max allowance` and the join silently degrades to a straight bridge segment between the two offset line ends | **unspecified** — deterministic and production-plausible (clipped miters are standard practice), but undocumented and unconfigurable; child contract must decide whether the 3× limit and bridge are the contract |
| near-parallel join (~180°) | `cross` magnitude below epsilon: no miter attempted, straight bridge | **intended** for straight-line continuation — regression-covered; the epsilon boundary itself is unspecified |

## 2. Concave boundaries — the critical finding

| fixture | observed behavior | classification |
| --- | --- | --- |
| U-shaped piece with a notch void | notch-interior edges offset **into the fabric** by the full allowance width (measured 10 mm inward on every notch wall); outer-edge offsets overlap inward notch geometry | **incorrect — production-critical bug** |
| deep narrow notch (8 mm wide, 60 mm deep) | same inversion on all notch walls | same bug |

Root cause: `outward_sign` in `compute_seam_allowance_boundary` decides the
offset direction per edge by testing the edge midpoint against the piece
**centroid**. That heuristic is sound only for edges visible from the
centroid — convex pieces and gentle concave curves (necklines, armscyes,
which is why canonical garments print correctly). For edges inside narrow
concavities the centroid sits on the fabric side, so the sign flips and the
allowance eats into the fabric instead of expanding into the void. The
winding-consistent sign (`winding_sign`) is already computed in the same
function but used only as a tie-breaker; using polygon winding uniformly is
the correct semantics for any simple polygon, convex or not.

Impact scope: real production pieces with slit-like concavities (vent
openings, deep necklines drafted as cut-outs, wrap openings, keyhole
details) print allowances that consume the fabric edge rather than extend
it — a maker cutting on that line ruins the piece. Canonical bodice/skirt/
trouser are unaffected because their concave curves are shallow enough for
the centroid heuristic.

Disposition: fix contract in the child issue — switch to winding-consistent
outward determination, with the U-shaped and deep-notch fixtures as golden
regression coverage. Reflex-vertex miter behavior must be specified in the
same contract (miter direction at concave joins differs from convex joins).

## 3. Traversal and winding

| fixture | observed behavior | classification |
| --- | --- | --- |
| rectangle wound clockwise vs counter-clockwise | identical offset output (bbox and geometry match exactly) | **intended** — regression-covered; winding invariance is required because schema v0 has no reverse flag and authors order boundary edges freely |
| reversed traversal of a curved edge | covered indirectly: inline spans are used exactly for this purpose (schema doc §2) | **intended** — documented in schema v0 |

## 4. Degenerate geometry

| fixture | observed behavior | classification |
| --- | --- | --- |
| zero-length edge (coincident consecutive points) | controlled error (`zero-length` in message) | **intended** — regression-covered (pre-existing) |
| tiny edge (0.01 mm) inside a normal piece | completes; offset shape indistinguishable from clean geometry | tolerated silently — **unspecified**; a minimum-edge validation may belong in structural validation rather than the offsetter |
| near-duplicate points (1 µm apart) | completes cleanly | **intended** — regression-covered |
| self-intersecting boundary (bowtie) | completes silently, producing meaningless geometry (offset bbox extended far beyond any correct interpretation) | **unspecified — should fail closed**; self-intersection detection belongs in piece validation with a controlled error, child contract |
| boundary not closed (gap) | controlled validation error via `validate_piece_closure` | **intended** — pre-existing coverage |

## 5. Allowance widths

| fixture | observed behavior | classification |
| --- | --- | --- |
| zero allowance | completes; output coincides with the boundary | **unspecified** — plausibly intended (edge without allowance), but undocumented |
| negative allowance | completes; offsets reflect inward with bizarre join geometry (8 segments for a rectangle, zigzag connectors crossing the piece) | **incorrect to accept silently** — negative allowances are meaningless in production; validation should reject them, child contract |
| huge allowance (100 mm on a 60×40 mm piece) | completes; overlapping self-intersecting output | tolerated — **unspecified**; a sanity bound relative to piece dimensions is a child-contract decision, not obviously validation's business |
| mixed per-edge allowances (10/40 mm alternating) | completes; each edge offsets by its own width, joins bridge the width difference | **intended** — regression-covered; per-edge widths are a schema feature |
| tiny allowance (0.1 mm) | completes | tolerated — **unspecified** alongside tiny edges |

## 6. Notches and markings

| fixture | observed behavior | classification |
| --- | --- | --- |
| notch at a boundary vertex | frame resolves through `boundary_point_frame`; tangent of the first matching edge is used — the *other* incident edge's tangent is ignored, so the V-notch orientation at a vertex is edge-order dependent | **unspecified** — visible in print only as orientation; child contract decides vertex-notch semantics |
| notch on a curve interior point | tangent from the containing cubic at the through-point — correct orientation | **intended** — regression-covered |
| notch point not on any boundary edge | falls back to nearest-polygon-point projection | **intended but worth disclosing** — regression-covered |
| notch V geometry (angle, depth, width) | fixed constants in the print pipeline; not configurable per notch or per piece | **schema-vNext candidate** — see the piece-metadata gap matrix |
| notch crossing the seam-allowance boundary | notches render on the boundary line only; no interaction with allowance geometry — a deep V-notch can extend past the allowance edge unchecked | **unspecified** — production correctness question for the child contract |

## Summary of dispositions

- **Incorrect (fix contracts needed):** concave-edge inversion (critical);
  negative allowances accepted silently.
- **Unspecified (contract decisions needed):** miter-limit/bridge
  semantics, self-intersecting boundaries (should fail closed), zero/tiny
  allowances and tiny edges, vertex-notch orientation, notch/allowance
  interaction.
- **Intended (regression-covered in this branch):** convex miters,
  winding invariance, mixed per-edge allowances, curved-notch tangents,
  projection fallback, zero-length/closure errors.
