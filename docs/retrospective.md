# Retrospective: what Matilda v1 taught us about expressing patterns as data

> Written at the pivot to the multi-user rebuild. This document captures the
> lessons that must survive regardless of which code does. The construction
> geometry itself lives in `docs/specs/*.md` — this document is about the
> *representation* semantics: what a pattern-definition format must be able
> to say, and what we learned trying to say it in TypeScript.

## 1. The core discovery: the document was already data

Matilda v1's central design accident turned out to be the right one. The
drafting board document is a pure JSON structure:

- **Points** carry formula strings: `{ kind: 'coords', xExpr, yExpr }` or
  `{ kind: 'offset', baseId, distanceExpr, angleExpr }`.
- **Segments** and **curves** are ordered references to shared point entities.
- **Pieces** are closed boundary-edge lists over those entities plus
  production markings (grainline, notches, dart intakes/folds, drill holes).
- The evaluator (`evaluateDocument`) is a *generic interpreter*: it knows
  nothing about bodices or skirts. The block generators were just factories
  emitting this data.

Consequence: roughly 80% of every block generator was declaration-shaped —
a table of `(label, xExpr, yExpr)` tuples plus edge lists. The TypeScript was
a delivery mechanism, not the content. This is why a data-driven rebuild is
a re-housing, not a re-invention.

## 2. The expression language: what it must be able to say

v1's formula DSL: numbers with unit suffixes (`mm`/`cm`/`in`), measurement
variables, `+ − × ÷`, parentheses, unary minus, `sqrt(x)`, `round(x, step)`,
and the injected `unitStep` (5mm metric / ¼″ imperial — rounding regenerates
when units change). No eval; a tiny AST compiler.

Everything in the skirt, bodice, and trouser drafts fit in that language —
including circle–line intersections (shoulder tips) via `sqrt`. What the
design-ops phase proved it *cannot* say, and the next format must:

1. **Point references.** Formulas can't reference other points (`@14.x`).
   Ops worked around this by *inlining* the target point's expression text
   (`(<x18 expr>) − S·0.2`). It composes, but it is verbose, fragile, and
   impossible for a human author. The evaluator already resolves point
   dependencies recursively (for `offset` constraints) — extending that to
   expression-level references is natural and is the single biggest
   ergonomics win for user-authored patterns.

2. **Measured geometry — `len()`.** The sleeve needs `armscye/3` where the
   armscye is itself a derived curve; the collars measure neckline edges.
   In v1, ops ran an internal `evaluateDocument` pass and *baked* the
   measured millimetre values into new formulas. That works but means the
   measurement is frozen until the op re-applies. A first-class expression
   function — `len(curveRef, fromLabel, toLabel)` — makes measurement a
   lazy, dependency-tracked part of evaluation: change the bust, the arc
   length re-derives, everything downstream follows, no re-application pass
   needed. This is the deepest requirement the format must satisfy: it makes
   the evaluation graph contain *geometry-dependent* edges, not just
   measurement-dependent ones.

3. **Conditionals / banding.** Size-band constants appear throughout the
   drafts (sleeve ease 10/12.5/15 by size, cap-height band 5 vs 3, armscye
   insets 2.5/2 vs 3/2.5 vs 3.5/3, CF raise only for sizes > 14). v1 baked
   the band choice at generation time from a `sizeIndex` param — meaning a
   size-12-authored pattern silently hard-codes size-12 bands. For a format
   meant to serve all sizes, banding must live in the definition:
   comparisons plus `select(cond, a, b)` at minimum; a `band(x, …)` table
   form is worth considering as sugar.

4. **What it does not need:** loops, variables/assignment, user-defined
   functions. Nothing in any draft needed them, and their absence keeps the
   language total (no non-termination), analysable (dependency extraction is
   trivial), and safe to evaluate untrusted — essential for user-submitted
   content.

## 3. Design operations are a feature library, not user programs

The ops phase produced nine operations. They divide cleanly:

| Class | Ops | Nature |
|---|---|---|
| Pure parametric transforms | shiftPoints, waist darts, slit | Re-declare expressions/edges; no measurement needed |
| Measured transforms | sleeve, collars, ruffle, neckline clamps | Need an internal evaluation pass to measure geometry |
| Structural transforms | boxPleat (slash-and-spread), neckline (edge replacement) | Split/rewire boundary graphs |

Two lessons:

1. **Ops compose correctly only because they output data.** Each op
   consumed and produced `{doc, pieces}` — the same JSON shape. Composition
   was free; ordering was the only semantic. This validates keeping the op
   *application* (kind + params) as data on the pattern/project.
2. **Ops themselves are genuinely procedural algorithms** — clamping,
   structural identification, sampling, rigid transforms. They cannot
   reasonably be user-authored JSON. The right line: ops are a *finite
   platform feature library* (like CAD features) that patterns reference.
   Creative authorship lives in the construction itself (points, curves,
   pieces, formulas); geometric transformations that mutate existing
   topology are platform capabilities. New ops are platform releases.

## 4. Structural identification is fragile — definitions need identity

A recurring cost in the ops: figuring out *which* edge was the neck edge or
centre edge. The heuristics (edge incident to the top of the centre
vertical; bottom-most edge is the hem) worked, but they are guesses — the
front-vent case already fails (ambiguous centre edges → no-op).

Root cause: the document model has no semantic roles. In a data format the
author can *say* it: edges and points should carry optional role tags
(`role: neckline | centre-front | hem | armscye | …`). Ops then target roles
instead of heuristics — no guessing, no ambiguity no-ops, and shared
patterns become self-describing. v1's point labels (`20`, `CB Hem`) were a
half-step in this direction but served traceability, not semantics.

## 5. The delta model was right — and lena2 proves it twice

Fitting alterations in v1 are post-evaluation offsets
(`finalPos = formulaPos + delta`) stored separately from the parametric
base — the base block is never destructively edited. Independently, lena2's
recipe system implements the same concept (`RecipeDelta` with staleness
detection against canonical edits). Two unrelated implementations arriving
at the same model is strong evidence it belongs in the rebuild:

- Users' personal modifications to a shared canonical pattern = deltas
  (overlays), not copies.
- Canonical updates invalidate or re-base deltas (lena2's `UpdatedAt` drift
  detection is the reference behaviour).
- "Modify for my own use" is therefore cheap — no copy-per-user explosion —
  and upstreaming a modification back to canonical is a well-defined diff.

## 6. Verification is golden fixtures, and they carry forward

The correctness asset of v1 is not code — it is the set of *verified
numbers*: size-12 reference values for every block (positions like
`x14 = 175`, measured armscye spans, collar lengths), each validated
through user visual review. Any port — Rust kernel or JSON definitions —
is correct iff it reproduces those numbers.
The migration-validation strategy is therefore mechanical:

1. Record v1's evaluated geometry for canonical fixtures (size-12 profiles)
   as golden JSON.
2. Port/re-express; assert equality within tolerance.
3. No additional re-verification is needed — the fixtures *are* the
   prior verification, executable.

## 7. What the code-first generator model cost

Being honest about the pain that motivated the pivot:

- Every new block/op required a TypeScript release cycle — impossible for
  user-authored content.
- Expression inlining for cross-references produced unreadable formulas
  (`((...)+(...))-...`) that are hard to debug in the inspector.
- Baked measurements (armscye lengths) go stale unless ops re-apply —
  a pipeline-complexity cost that `len()` eliminates entirely.
- Size banding frozen at generation time is wrong for made-to-measure use.
- No semantic roles meant heuristics, and heuristics meant no-op surprises.

## 8. What should carry forward unchanged

- **Millimetres canonically**; imperial display-only; `unitStep` rounding.
- **Catmull-Rom through-point curves** with tension — drafting curves are
  specified by the points they pass through, never control points. This
  matches how patternmakers actually draft and proved right throughout.
- **True-offset seam allowances** with mitered joins (`computeSeamAllowanceBoundary`).
- **Pieces as boundary + markings**, not fills — the print pipeline consumes
  exactly this.
- **Pure functional document operations** (doc-in, doc-out) — undo/redo,
  op composition, and testing all depend on it.
