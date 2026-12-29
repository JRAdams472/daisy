# Pattern definition schema v0

> Status: draft for review. The JSON format in which patterns are authored,
> stored, shared, and approved in the rebuild. Design rationale in
> `retrospective.md`; this document is the format itself, ending with
> a basic skirt block expressed end-to-end as the proof of expressiveness.

## 1. Design decisions (summary)

1. **References are author-chosen names, not generated ids.** A definition
   is written and diffed by humans: `"back side waist"` means something;
   `p47` does not. Names are unique within a definition.
2. **The document model ports as-is**: points with formula constraints,
   segments, Catmull-Rom curves, layers; pieces as boundary edges plus
   markings. All positions in canonical millimetres.
3. **Expressions gain point references, comparisons/selection, and `len()`**
   — the three gaps proven by v1 (retrospective §2). Nothing else is added.
4. **Semantic roles are first-class** on edges and points (`neckline`,
   `centre-back`, `hem`, `armscye`, …) so ops target meaning, not
   heuristics.
5. **Ops are invoked, not defined.** A definition may apply platform ops by
   kind + params; op implementations are platform releases. Ops that
   generate geometry write their output into the same entity format.
6. **Ease and construction constants are parameters too**, alongside body
   measurements — one flat parameter space with defaults, so a shared
   pattern is tunable without forking.
7. **Validation is structural + evaluability**: unknown references, cyclic
   dependencies, negative sqrt domains on canonical fixtures, degenerate
   geometry. Validation never trusts the client — it runs server-side on
   submission.

## 2. Schema

```jsonc
{
  "schemaVersion": 1,
  "meta": {
    "name": "Basic skirt",
    "description": "…",
    "source": "internal",             // free-form provenance
    "tags": ["skirt", "block"],
    "authorUserId": 0,               // filled by the server
    "parentId": null                  // set when derived from another pattern
  },

  // Flat parameter space: body measurements + construction constants.
  "parameters": {
    "waist":            { "kind": "body", "defaultMm": 680, "minMm": 400, "maxMm": 1600 },
    "hip":              { "kind": "body", "defaultMm": 940, "minMm": 600, "maxMm": 1800 },
    "hipDepth":         { "kind": "body", "defaultMm": 206 },
    "skirtLength":      { "kind": "body", "defaultMm": 600 },
    "waistEase":        { "kind": "construction", "defaultMm": 20 },
    "hipEase":          { "kind": "construction", "defaultMm": 40 },
    "sideWaistRise":    { "kind": "construction", "defaultMm": 12 },
    "backDart1Length":  { "kind": "construction", "defaultMm": 135 }
    // …
  },

  "layers": [
    { "id": "construction", "visible": true },
    { "id": "back", "visible": true }
  ],

  "points": {
    "cb waist": {
      "layer": "back",
      "x": "0", "y": "0",
      "roles": ["centre-back", "waistline"]
    },
    "back side hip": {
      "layer": "back",
      "x": "round((hip + hipEase) / 4 - 5, unitStep)",
      "y": "hipDepth"
    }
    // …
  },

  // Segments and curves reference points by name. Curves are Catmull-Rom
  // through-point curves with tension (never control points).
  "segments": {
    "cb seam": { "layer": "back", "from": "cb waist", "to": "cb hem",
                 "roles": ["centre-back"] }
  },
  "curves": {
    "back waist": { "layer": "back", "tension": 0.8,
                    "through": ["cb waist", "back waist mid", "back side waist"],
                    "roles": ["waistline"] }
  },

  "pieces": [
    {
      "id": "back", "name": "Back", "cutQuantity": 2, "mirrorPair": true,
      "boundary": [
        { "edge": { "segment": "cb seam" }, "allowanceMm": 15 },
        { "edge": { "points": ["cb hem", "back side hem"] }, "allowanceMm": 40 }
        // …
      ],
      "grainline": { "from": "back grainline top", "to": "back grainline bottom" },
      "notches": [{ "point": "back hip notch", "style": "single" }],
      "dartIntakes": ["bd1 left leg", "bd1 right leg"],
      "dartFolds": ["bd1 fold"],
      "drillHoles": [{ "center": "bd1 drill", "radiusMm": 3 }]
    }
  ],

  // Platform ops applied at generation time (retrospective §3). Order = apply order.
  "ops": [
    { "kind": "sleeve", "params": { "sizeIndex": 12 } }
  ]
}
```

### Boundary edge forms

An edge is either a reference to a defined entity (`{"segment": name}` /
`{"curve": name}`) or an inline anonymous span (`{"points": [a, b]}` /
`{"points": […], "tension": t}`) — inline spans cover edges that exist only
inside the piece, like hem runs between two points. A two-point inline span
without `tension` is straight; otherwise an inline span is interpolated as a
Catmull-Rom through-point curve with default tension `1`.

Boundary edges are directed in the order written. A segment or curve entity
reference traverses that entity in its stored `from`→`to` or `through` order;
schema v0 has no reverse flag. When a piece boundary needs the opposite
direction, use an inline ordered point span rather than duplicating the named
construction entity. Named entities should still carry the semantic role and
remain available for measurement and operations.

## 3. Expression language v1

Superset of v1's DSL. Untrusted-input safe: no eval, no loops, total.

```
expr     := comparison (('=='|'!='|'<'|'<='|'>'|'>=') comparison)?
comparison := term (('+'|'-') term)*
term     := unary (('*'|'/') unary)*
unary    := ('+'|'-') unary | primary
primary  := number[unit] | ident | pointref | func '(' args ')' | '(' expr ')'
pointref := 'point' '(' string ')' '.' ('x'|'y')
func     := 'sqrt' | 'round' | 'select' | 'len' | 'min' | 'max' | 'abs'
```

- **Numbers** with optional `mm`/`cm`/`in` suffixes, canonicalised to mm.
- **Identifiers** resolve to parameters; `unitStep` is injected by the
  evaluator (5mm metric / 6.35mm imperial).
- **Point references** use the quoted suffix form `point("cb waist").x` or
  `point("cb waist").y`. Resolution is lazy and dependency-tracked through
  the evaluation graph, with cycle detection included.
- **`select(cond, a, b)`** — cond non-zero ⇒ a. Covers size banding;
  nested `select` or a later `band()` sugar handles multi-band tables.
- **`len("curveOrSegment", "fromPoint", "toPoint")`** — arc length of the
  sub-span between two through/endpoints on a named segment or curve.
  First-class lazy measurement: the evaluator treats it as a dependency on
  the positions of the edge's points (retrospective §2.2). This eliminates
  v1's bake-and-re-apply pipeline entirely. Inline piece-boundary spans are
  not valid `len()` targets; name the geometry as a segment or curve when it
  must be measured.
- **`min`/`max`/`abs`** — cheap, and they cover clamping patterns that v1
  ops needed imperatively.

## 4. Size banding in definitions

v1 baked band choices at generation time — wrong for made-to-measure. In
the schema, band constants become computed parameters or inline selects:

```jsonc
"sleeveEase": {
  "kind": "construction",
  "defaultMm": 10,
  "expr": "select(sizeIndex > 20, 15, select(sizeIndex > 14, 12.5, 10))"
}
```

A parameter with an `expr` is derived (not user-set). `sizeIndex` is a body
parameter of the standard size charts; made-to-measure profiles set it
explicitly or the banding degrades gracefully.

## 5. Skirt block, expressed end-to-end

Direct transcription of `src/blocks/skirt.ts` (defaults: waistEase 20,
hipEase 40, sideWaistRise 12, darts 135/115/100, panelGap 60; allowances
waist 10 / side 15 / hem 40 / centre 15; curve tension 0.8). Derived
quantities use v1's exact formulas:

```jsonc
{
  "schemaVersion": 1,
  "meta": { "name": "Basic skirt block", "source": "internal", "tags": ["skirt","block"] },
  "parameters": {
    "waist":       { "kind": "body", "defaultMm": 680 },
    "hip":         { "kind": "body", "defaultMm": 940 },
    "hipDepth":    { "kind": "body", "defaultMm": 206 },
    "skirtLength": { "kind": "body", "defaultMm": 600 },
    "waistEase":   { "kind": "construction", "defaultMm": 20 },
    "hipEase":     { "kind": "construction", "defaultMm": 40 },
    "sideWaistRise": { "kind": "construction", "defaultMm": 12 },
    "panelGap":    { "kind": "construction", "defaultMm": 60 },
    "backDart1Length": { "kind": "construction", "defaultMm": 135 },
    "backDart2Length": { "kind": "construction", "defaultMm": 115 },
    "frontDartLength": { "kind": "construction", "defaultMm": 100 },

    "S":          { "kind": "derived", "expr": "((hip + hipEase) - (waist + waistEase)) / 2" },
    "BH":         { "kind": "derived", "expr": "round((hip + hipEase) / 4 - 5, unitStep)" },
    "FH":         { "kind": "derived", "expr": "round((hip + hipEase) / 4 + 5, unitStep)" },
    "sideIntake": { "kind": "derived", "expr": "round(0.22 * S, unitStep)" },
    "bd1":        { "kind": "derived", "expr": "round(0.18 * S, unitStep)" },
    "bd2":        { "kind": "derived", "expr": "round(0.14 * S, unitStep)" },
    "fd":         { "kind": "derived", "expr": "round(S - 2 * sideIntake - bd1 - bd2, unitStep)" },
    "backWaistWidth":  { "kind": "derived", "expr": "BH - sideIntake" },
    "frontWaistWidth": { "kind": "derived", "expr": "FH - sideIntake" },
    "x1":  { "kind": "derived", "expr": "round(backWaistWidth / 3, unitStep)" },
    "x2":  { "kind": "derived", "expr": "round(2 * backWaistWidth / 3, unitStep)" },
    "fx0": { "kind": "derived", "expr": "BH + panelGap" },
    "cfx": { "kind": "derived", "expr": "fx0 + FH" },
    "xf":  { "kind": "derived", "expr": "round(cfx - 0.65 * frontWaistWidth, unitStep)" }
  },
  "layers": [
    { "id": "construction" }, { "id": "back" }, { "id": "front" }, { "id": "markings" }
  ],
  "points": {
    "cb waist":          { "layer": "back", "x": "0", "y": "0", "roles": ["centre-back"] },
    "cb hip":            { "layer": "back", "x": "0", "y": "hipDepth" },
    "cb hem":            { "layer": "back", "x": "0", "y": "skirtLength", "roles": ["centre-back","hem"] },
    "back side hip":     { "layer": "back", "x": "BH", "y": "hipDepth" },
    "back side hem":     { "layer": "back", "x": "BH", "y": "skirtLength", "roles": ["hem"] },
    "back side waist":   { "layer": "back", "x": "backWaistWidth", "y": "-sideWaistRise" },
    "back side hipmid":  { "layer": "back", "x": "BH - 0.25 * sideIntake", "y": "hipDepth * 0.5" },
    "back waist mid":    { "layer": "back", "x": "0.5 * backWaistWidth", "y": "-0.25 * sideWaistRise" },
    "bd1 left":  { "layer": "back", "x": "x1 - bd1 / 2", "y": "-0.15 * sideWaistRise" },
    "bd1 right": { "layer": "back", "x": "x1 + bd1 / 2", "y": "-0.15 * sideWaistRise" },
    "bd1 tip":   { "layer": "back", "x": "x1", "y": "backDart1Length" },
    "bd2 left":  { "layer": "back", "x": "x2 - bd2 / 2", "y": "-0.45 * sideWaistRise" },
    "bd2 right": { "layer": "back", "x": "x2 + bd2 / 2", "y": "-0.45 * sideWaistRise" },
    "bd2 tip":   { "layer": "back", "x": "x2", "y": "backDart2Length" },
    "bd1 mid":   { "layer": "back", "x": "x1", "y": "-0.15 * sideWaistRise" },
    "bd2 mid":   { "layer": "back", "x": "x2", "y": "-0.45 * sideWaistRise" },

    "cf waist":          { "layer": "front", "x": "cfx", "y": "0", "roles": ["centre-front"] },
    "cf hip":            { "layer": "front", "x": "cfx", "y": "hipDepth" },
    "cf hem":            { "layer": "front", "x": "cfx", "y": "skirtLength", "roles": ["centre-front","hem"] },
    "front side hip":    { "layer": "front", "x": "fx0", "y": "hipDepth" },
    "front side hem":    { "layer": "front", "x": "fx0", "y": "skirtLength", "roles": ["hem"] },
    "front side waist":  { "layer": "front", "x": "fx0 + sideIntake", "y": "-sideWaistRise" },
    "front side hipmid": { "layer": "front", "x": "fx0 + 0.25 * sideIntake", "y": "hipDepth * 0.5" },
    "front waist mid":   { "layer": "front", "x": "cfx - 0.5 * frontWaistWidth", "y": "-0.25 * sideWaistRise" },
    "fd left":  { "layer": "front", "x": "xf - fd / 2", "y": "-0.35 * sideWaistRise" },
    "fd right": { "layer": "front", "x": "xf + fd / 2", "y": "-0.35 * sideWaistRise" },
    "fd tip":   { "layer": "front", "x": "xf", "y": "frontDartLength" },
    "fd mid":   { "layer": "front", "x": "xf", "y": "-0.35 * sideWaistRise" },

    "back grainline top":     { "layer": "markings", "x": "30", "y": "80" },
    "back grainline bottom":  { "layer": "markings", "x": "30", "y": "skirtLength - 30" },
    "back hip notch":   { "layer": "markings", "x": "BH", "y": "hipDepth" },
    "bd1 drill":  { "layer": "markings", "x": "x1", "y": "backDart1Length - 12" },
    "bd2 drill":  { "layer": "markings", "x": "x2", "y": "backDart2Length - 12" },
    "front grainline top":    { "layer": "markings", "x": "cfx - 30", "y": "80" },
    "front grainline bottom": { "layer": "markings", "x": "cfx - 30", "y": "skirtLength - 30" },
    "front hip notch":  { "layer": "markings", "x": "fx0", "y": "hipDepth" },
    "fd drill":   { "layer": "markings", "x": "xf", "y": "frontDartLength - 12" }
  },
  "segments": {
    "cb seam":        { "layer": "back", "from": "cb waist", "to": "cb hem", "roles": ["centre-back"] },
    "back hem":       { "layer": "back", "from": "cb hem", "to": "back side hem", "roles": ["hem"] },
    "back side seam lower": { "layer": "back", "from": "back side hip", "to": "back side hem", "roles": ["side-seam"] },
    "cf seam":        { "layer": "front", "from": "cf waist", "to": "cf hem", "roles": ["centre-front"] },
    "front hem":      { "layer": "front", "from": "front side hem", "to": "cf hem", "roles": ["hem"] },
    "front side seam lower": { "layer": "front", "from": "front side hip", "to": "front side hem", "roles": ["side-seam"] },
    "bd1 left leg":  { "layer": "back", "from": "bd1 left", "to": "bd1 tip" },
    "bd1 right leg": { "layer": "back", "from": "bd1 right", "to": "bd1 tip" },
    "bd2 left leg":  { "layer": "back", "from": "bd2 left", "to": "bd2 tip" },
    "bd2 right leg": { "layer": "back", "from": "bd2 right", "to": "bd2 tip" },
    "bd1 fold": { "layer": "back", "from": "bd1 tip", "to": "bd1 mid" },
    "bd2 fold": { "layer": "back", "from": "bd2 tip", "to": "bd2 mid" },
    "fd left leg":  { "layer": "front", "from": "fd left", "to": "fd tip" },
    "fd right leg": { "layer": "front", "from": "fd right", "to": "fd tip" },
    "fd fold": { "layer": "front", "from": "fd tip", "to": "fd mid" },
    "back hip guide":  { "layer": "construction", "from": "cb hip", "to": "back side hip" },
    "front hip guide": { "layer": "construction", "from": "front side hip", "to": "cf hip" }
  },
  "curves": {
    "back side seam upper":  { "layer": "back", "tension": 0.8, "through": ["back side waist", "back side hipmid", "back side hip"], "roles": ["side-seam"] },
    "back waist":  { "layer": "back", "tension": 0.8, "through": ["cb waist", "back waist mid", "back side waist"], "roles": ["waistline"] },
    "front side seam upper": { "layer": "front", "tension": 0.8, "through": ["front side waist", "front side hipmid", "front side hip"], "roles": ["side-seam"] },
    "front waist": { "layer": "front", "tension": 0.8, "through": ["front side waist", "front waist mid", "cf waist"], "roles": ["waistline"] }
  },
  "pieces": [
    {
      "id": "back", "name": "Back", "cutQuantity": 2, "mirrorPair": true,
      "boundary": [
        { "edge": { "points": ["cb waist", "cb hem"] }, "allowanceMm": 15 },
        { "edge": { "points": ["cb hem", "back side hem"] }, "allowanceMm": 40 },
        { "edge": { "points": ["back side hem", "back side hip"] }, "allowanceMm": 15 },
        { "edge": { "points": ["back side hip", "back side hipmid", "back side waist"], "tension": 0.8 }, "allowanceMm": 15 },
        { "edge": { "points": ["back side waist", "back waist mid", "cb waist"], "tension": 0.8 }, "allowanceMm": 10 }
      ],
      "grainline": { "from": "back grainline top", "to": "back grainline bottom" },
      "notches": [{ "point": "back hip notch", "style": "single" }],
      "dartIntakes": ["bd1 left leg", "bd1 right leg", "bd2 left leg", "bd2 right leg"],
      "dartFolds": ["bd1 fold", "bd2 fold"],
      "drillHoles": [{ "center": "bd1 drill", "radiusMm": 5 }, { "center": "bd2 drill", "radiusMm": 5 }]
    },
    {
      "id": "front", "name": "Front", "cutQuantity": 2, "mirrorPair": true,
      "boundary": [
        { "edge": { "points": ["front side waist", "front waist mid", "cf waist"], "tension": 0.8 }, "allowanceMm": 10 },
        { "edge": { "points": ["cf waist", "cf hem"] }, "allowanceMm": 15 },
        { "edge": { "points": ["cf hem", "front side hem"] }, "allowanceMm": 40 },
        { "edge": { "points": ["front side hem", "front side hip"] }, "allowanceMm": 15 },
        { "edge": { "points": ["front side hip", "front side hipmid", "front side waist"], "tension": 0.8 }, "allowanceMm": 15 }
      ],
      "grainline": { "from": "front grainline top", "to": "front grainline bottom" },
      "notches": [{ "point": "front hip notch", "style": "double" }],
      "dartIntakes": ["fd left leg", "fd right leg"],
      "dartFolds": ["fd fold"],
      "drillHoles": [{ "center": "fd drill", "radiusMm": 5 }]
    }
  ],
  "ops": []
}
```

## 6. Proof obligations

This schema is validated when:

1. A from-schema evaluator reproduces v1's size-12 skirt fixture positions
   exactly (`x1 = 80`, `BH = 245`, `fd = 60`, … — values in
   `src/blocks/__tests__/skirt.test.ts`).
2. The bodice, trouser, sleeve, collar, and box-pleat constructions
   transcribe without new language features beyond §3 — or the schema
   version bumps deliberately.
3. Validation catches: unknown name references, dependency cycles
   (including through `len()`), degenerate curves (< 2 through-points),
   non-closed piece boundaries.

## 7. Open questions (resolve at implementation time)

- Versioning of platform ops invoked by `ops[]` (recommendation: op kinds
  version with the platform; patterns record the platform version they were
  authored against).

## 8. Production geometry validation semantics (#41)

This section is the normative contract for seam-allowance, boundary, and
notch geometry validation. It resolves every behavior the adversarial
catalog (`docs/cad-modernization/seam-allowance-adversarial-catalog.md`)
classified as unspecified. Validation is fail-closed: violations are
controlled errors naming the piece, never silent wrong geometry. Because
validation lives in the kernel, server-side submission validation inherits
it unchanged.

### 8.1 Allowance widths

- **Negative allowances are rejected** in structural validation
  (`validate_definition`) with a controlled error naming the piece. A
  negative allowance is meaningless in production — it does not represent
  any cuttable geometry. NaN and infinite allowances were already rejected
  by the finite check; zero is **valid** and means the edge carries no
  allowance (the offset coincides with the boundary edge).
- **Tiny positive allowances pass through unvalidated.** There is no
  minimum allowance width: sub-millimetre allowances are unusual but
  meaningful (e.g. edge-to-edge seams in fine work), and a floor would be
  an opinionated authoring restriction the schema has no basis for.
- **Huge allowances pass through unvalidated.** Overlapping or
  self-intersecting allowance output on small pieces is geometrically
  correct output for the input, and a sanity bound relative to piece
  dimensions cannot distinguish intent from error. The narrow-void overlap
  inside deep concavities (allowance wings crossing when the void is
  narrower than twice the allowance) is likewise correct geometry for the
  input, not a validation failure.

### 8.2 Boundary self-intersection

- **Proper (transversal) crossings are rejected** with a controlled error
  naming the piece. Bowtie/figure-eight boundaries have no meaningful
  interior, so no correct allowance geometry exists for them. Detection
  runs on the evaluated boundary polygon in the kernel evaluation pass.
- **Endpoint touches and collinear overlaps are permitted.** Dart slits
  legitimately produce self-touching boundaries: the boundary descends one
  dart leg and ascends the other, and the waist runs on either side of the
  mouth overlap collinearly (canonical trouser-front exhibits exactly
  this). This is intended authoring structure, not degeneracy — the
  overlapping region is the same fabric edge traversed twice, which is how
  slit openings are represented.
- **Touching within epsilon is classified as touching, not crossing.**
  Requiring authors to maintain numerical clearance would make legitimate
  slit geometry fragile; the transversal-crossing test uses strict interior
  parameters, so near-touches resolve to the permitted touching class.
- **Crossings within 1.0 mm of a boundary vertex classify as corner-region
  touching.** Endpoint neighborhoods are where legitimate slit and corner
  structure concentrates, and sub-millimetre hooks at curve corners —
  which splines through nearly-coincident corner points can produce even
  in otherwise sound construction — are production-irrelevant at print
  scale (sub-line-width). The proper-crossing rejection targets interior
  crossings — bowtie/figure-eight topology — which occur away from
  vertices and are unaffected by this tolerance. A crossing exactly at a
  vertex is already endpoint-touching under the previous clause; the 1.0 mm
  radius is the numerical-noise generalization of the same permission.
  This tolerance is a fixed kernel constant for the same reason as the
  miter limit (§8.3).

### 8.3 Corner joins and the miter limit

- At convex vertices the miter point is the intersection of the adjacent
  offset lines; at reflex vertices the join bridges the offset line ends
  (documented in `pieces.rs` since #40).
- **The miter limit is `3 × the larger incident allowance`.** When the
  miter length would exceed the limit — at acute corners below about 39°
  for equal allowances — the join degrades to a straight bridge segment
  between the offset line ends. Clipped miters are standard production
  practice; the bridge prevents unbounded spike geometry.
- The limit is a **fixed kernel constant, not configurable**. Making it
  per-piece or per-edge data is a schema-vNext decision (#44), not
  semantics v0 can express. Near-parallel joins (cross magnitude below
  epsilon, i.e. straight-line continuation) never attempt a miter.

### 8.4 Degenerate edges

- **Zero-length edges error** (pre-existing behavior, unchanged).
- **Tiny positive-length edges pass through.** Near-duplicate points are
  legitimate authoring; the kernel does not impose a minimum edge length.
  Authors are responsible for print-scale sanity, which is a visual
  review concern rather than a validation one.

### 8.5 Vertex-notch orientation

- A notch at a boundary vertex orients along the **angle bisector of the
  two incident edge tangents** (both taken as unit vectors pointing away
  from the vertex; the bisector is their normalized sum). This replaces
  the previous edge-order-dependent behavior where whichever incident edge
  appeared first in the boundary array won.
- Degenerate reversal (incident tangents exactly opposed, bisector
  undefined) falls back to the first incident edge tangent.
- Notches on edge interiors use the containing edge tangent as before;
  notches off the boundary project to the nearest boundary point as
  before. Both behaviors are unchanged.

### 8.6 Notch and allowance interaction

- **Notches are independent overlay markings.** They render on the seam
  (boundary) line only and are not validated against allowance geometry.
  In production a notch is clipped into the allowance at making time;
  its printed depth bearing no relation to the allowance width is normal
  and intended. Notch geometry constants are fixed in v0; configurable
  notch geometry is a schema-vNext candidate tracked in the piece-metadata
  gap matrix.

