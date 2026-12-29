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
reference traverses that entity in its stored `from`→`to` or `through` order
unless the reference carries `"reverse": true` (§9.5). When a piece boundary
needs the opposite direction without reverse, use an inline ordered point
span rather than duplicating the named construction entity — noting that
inline spans lose entity identity for `len()` and labeling. Named entities
should still carry the semantic role and remain available for measurement
and operations.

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
  and intended. Notch geometry is configurable per notch since schema
  vNext (#44); see §9.1. The defaults exactly equal the v0 fixed constants.

## 9. Piece metadata vNext (#44)

Schema vNext is an **additive-minor** evolution per the versioning policy:
every addition is optional-with-defaults, so schema v0 documents remain
valid unchanged and evaluate identically. No migration chain exists.

### 9.1 Richer notch geometry

`Notch` gains three optional fields; defaults reproduce the v0 fixed print
constants exactly:

```jsonc
{ "point": "back hip notch", "style": "single",
  "depthMm": 4.0, "widthMm": 6.0, "angleDeg": 73.7 }
```

- **`depthMm`** — depth of the V into the fabric, measured along the inward
  normal from the boundary. Optional; positive finite; default `4.0` mm
  (the v0 constant).
- **`widthMm`** — mouth width of the V at the boundary. Optional; positive
  finite; mutually exclusive with `angleDeg`. When neither is present the
  default is `6.0` mm (the v0 constant: half-width 3 mm each side).
- **`angleDeg`** — opening angle of the V in degrees. Optional; positive
  finite; strictly below 170; mutually exclusive with `widthMm`. When
  present the mouth width derives as `2 · depthMm · tan(angleDeg / 2)`.
  (`angleDeg` 73.7397… with depth 4 reproduces the v0 6 mm mouth exactly.)

`widthMm` and `angleDeg` are alternative specifications of the same degree
of freedom; a notch carrying both is a controlled validation error.
Non-finite or non-positive values for any of the three fields are
controlled validation errors. Double notches apply the same geometry to
both marks. Notches remain independent overlay markings per §8.6 — richer
geometry changes rendering only, never validation against allowances.

### 9.2 Internal construction and marking paths

A piece gains an optional `internalPaths` list — production-critical marks
that must print inside the piece and travel with it in print packing
(pocket placement lines, buttonhole marks, topstitching guides, fold
guides beyond dart folds):

```jsonc
"internalPaths": [
  { "edge": { "segment": "pocket placement" }, "style": "placement" },
  { "edge": { "curve": "lapel roll" }, "style": "foldGuide" }
]
```

- **`edge`** — any boundary edge form (§2): a segment or curve entity
  reference, or an inline point span. Entity references keep the entity
  name available for `len()` and point labeling, exactly like boundary
  edges.
- **`style`** — one of `placement`, `buttonhole`, `topstitching`,
  `foldGuide`. Print mapping: `placement` → dashed, `buttonhole` → solid
  marking weight, `topstitching` → dash-dot, `foldGuide` → dotted (the
  same visual vocabulary dart folds already use).

Print semantics: internal paths render inside the piece, within the
piece's primitive span, so print packing carries them with the piece
automatically. Layer visibility is honored — a path on a hidden layer does
not print, matching all other printables. Internal paths are markings,
never construction geometry: they do not affect the boundary, allowances,
or validation of the piece outline.

Validation: referencing an unknown entity is a controlled error naming the
piece and path. Referencing an entity that is already part of the piece's
own boundary is a controlled error (the boundary already renders it;
duplication is meaningless). Referencing an entity owned by another
piece's boundary is permitted — construction geometry is shared — because
ownership rules govern print labeling, not geometric reuse.

### 9.3 Cut-on-fold semantics

A piece gains an optional `foldEdge` — the index (into `boundary`) of the
edge that is a fabric fold line:

```jsonc
{ "id": "back", "boundary": [ … ], "foldEdge": 0 }
```

Semantics:

- **No allowance on the fold.** The fold edge's seam allowance is zero by
  construction. Writing a non-zero `allowanceMm` on the fold edge is a
  controlled validation error — the contradiction is an authoring mistake,
  not a meaningful state. (The designation itself is what removes the
  allowance; authors write `"allowanceMm": 0` explicitly.)
- **Fold marking in print.** The fold edge renders with the universal
  cut-on-fold notation: short ticks perpendicular to the edge pointing
  into the fabric — 8 mm long, starting 10 mm in from each end of the
  edge — plus the text `fold` at the edge midpoint, offset 6 mm inward,
  at 3 mm. The edge line itself renders as outline exactly like any other
  boundary edge.
- **Validation.** A `foldEdge` index outside the boundary array is a
  controlled validation error naming the piece. Fold edges are typically
  straight but a curved fold edge is not forbidden — the notation applies
  to whatever edge geometry is present.
- **Cloth interaction.** Fold edges are exactly the mirror-closure lines
  the N9 drape solver simulates for mirrored garment halves. This issue
  documents the correspondence only; no solver change is in scope. A
  future assembly arc can consume `foldEdge` directly instead of
  re-deriving mirror structure.

### 9.4 Piece labels

A piece gains an optional `label` — sewist-facing text inside the piece
boundary:

```jsonc
"label": { "template": "{name} — cut {quantity} · size {sizeIndex}", "sizeMm": 3.5 }
```

- **`template`** — bounded to 200 characters. Supported placeholders,
  substituted at print time: `{name}` (piece name), `{quantity}` (cut
  quantity), `{patternName}` (pattern meta name), `{sizeIndex}` (the
  evaluated `sizeIndex` parameter, rendered as an integer when integral),
  `{date}` (the print date, substituted from explicit print metadata the
  caller supplies; empty when none is supplied — the kernel itself is
  deterministic and never reads a clock). Any other `{…}` placeholder is a
  controlled validation error listing the supported set.
- **`sizeMm`** — optional; positive finite; default `3.5` mm.

When `label` is absent the v0 default rendering applies unchanged: the
piece name at the centroid at 4 mm with `Cut N` below it at 3 mm. When
present, the template output replaces both lines, printed at the centroid
at `sizeMm`. Piece labels print inside their piece's primitive span, so
packing keeps label and piece together — labels can never overlap across
packed pieces because piece boxes never overlap.

### 9.5 Reverse-traversal flag on entity edge references

`EdgeRef` segment and curve references gain an optional `reverse` boolean
(default `false`):

```jsonc
{ "edge": { "segment": "cb seam", "reverse": true }, "allowanceMm": 15 }
```

`true` traverses the entity in reverse order (`to`→`from` for segments,
reversed `through` order for curves). This restores entity identity for
boundary edges that must run opposite the entity's stored direction:
previously the only expression was an inline reversed point span, which
loses the entity reference — breaking `len()` targets, point labeling,
and entity naming in print and piece ownership. The inline-span workaround
remains valid for edges that exist only inside the piece.

`reverse` on an inline point span is meaningless — the author controls the
point order directly — and its presence (true or false) is a controlled
validation error. Reversal composes with everything downstream: closure
validation, boundary polygons, allowances, notch frames, and print all
consume the effective traversal order, so no downstream code special-cases
the flag.
