# Production-piece metadata — gap matrix

> Workstream 2 of the CAD modernization discovery (#31). Status: **proposal
> for user decision**. Every schema-vNext candidate is marked **accept**
> (child-issue implementation recommended), **reject**, or **defer** with a
> concrete reason. Nothing here is implemented.

## Current schema-v0 piece capabilities

Per piece: `id`, `name`, `cutQuantity`, `mirrorPair`, directed boundary
edges with per-edge fixed-millimetre `allowanceMm`, `grainline` (two point
references), `notches` (point + single/double style), `dartIntakes` /
`dartFolds` (segment references), `drillHoles` (center + radius). Piece
names print at the centroid. No reverse-traversal flag (inline spans are
the documented workaround). No internal paths, labels, anchors, fold
semantics, layout constraints, or per-notch geometry.

## The matrix

| candidate | concrete Daisy use case | current workaround | schema cost | migration cost | print/export impact | cloth/3D impact | verdict |
| --- | --- | --- | --- | --- | --- | --- | --- |
| richer notch geometry (angle/depth/width per notch) | production V-notches of controlled depth; shallow sleeve-cap notches vs deep tailor tacks | fixed print constants; one size fits all | small: optional fields on `Notch` | trivial: defaults match current constants | visible: notch depth/angle render | none | **accept** — cheap, concrete production need |
| notch count beyond double (triple) | some drafting systems use triple notches for back/sleeve-back | double only | trivial: enum variant | none | trivial | none | **defer** — no canonical garment needs it; add when a concrete pattern does |
| internal construction/marking paths | pocket placement lines, buttonhole marks, topstitching guides, fold lines beyond darts | abuse the `markings` layer — visible in the board, not piece-owned, does not travel with the piece in print packing | moderate: `internalPaths` referencing segments/curves with a style enum | additive, optional | significant: these marks are production-critical and must print inside pieces | none (markings are not structural) | **accept** — the strongest gap; pocket placement is impossible to express correctly today |
| anchor/placement points (grainline-independent) | piece-to-piece matching points for alignment in layout; drill holes already cover marking holes | drill holes semantically overloaded | small: optional list on piece | additive | minor | minor: anchors could inform assembly in future | **defer** — drill holes cover the concrete cases; no evidence yet for a distinct concept |
| cut-on-fold semantics | centre-back skirt panels, centre-front bodice cut on fold are ubiquitous in canonical garments | none — the pattern must draft a full-width piece or the maker must know | small: `foldEdge` index or role reference | additive | visible: fold marking + no allowance option on fold edge | significant: fold edges are exactly the mirror-closure lines the N9 solver already simulates | **accept** — canonical garments need it; interacts with allowance (no allowance on fold) and with cloth assembly |
| layout constraints (grain-parallel, no-flip, nap direction) | nap-sensitive fabrics, one-way prints; mirrored pieces must not flip | `mirrorPair` boolean only | moderate: enum + optional fields | additive | packing algorithm must honor constraints in print layout | none | **defer** — real but print-packing work; no user requirement yet; speculatively designing constraint solving now is waste |
| piece labels / passmarks (sewist-facing text inside piece) | "back — cut 2", size/date/author annotation inside the piece boundary | piece name at centroid only | small: formatted label template or additional text fields | additive | visible | none | **accept** — cheap, universally expected in production output |
| formula-driven allowances | allowance proportional to hem depth or size; e.g. `hem allowance = skirtLength / 10` | fixed mm per edge | moderate: `allowanceMm` becomes expression string | medium: existing numeric values migrate as literal expressions | none (evaluation already resolves before print) | moderate: cloth mesh uses allowance-derived boundaries? (no — cloth uses seam lines; unaffected) | **defer** — concrete but no canonical garment needs it; retrofitting expressions into a numeric field has real migration cost; revisit with first motivating pattern |
| node-specific allowance transitions (allowance width changes mid-edge) | hem allowance tapering at curved hems | split the edge into more edges | large: per-node allowance arrays | high complexity in joins | visible | none | **reject** — edge splitting already expresses it exactly; the complexity in miter logic is not worth it |
| reverse-traversal flag on entity edge references | boundary reusing a named curve in reverse without duplicating points inline | inline point spans (documented) | trivial: optional boolean | additive | none | none | **accept** — the inline-span workaround loses the entity reference, breaking `len()` targets and entity naming; cheap and fixes a real expressiveness hole |

## Explicitly rejected as non-semantic artifacts

Application-history and UI-state artifacts seen in prior-art formats —
canvas positions of piece labels, per-piece visibility toggles, tool
provenance ids, zoom/selection state — are **not** pattern data and are
rejected wholesale: Daisy stores durable meaning, not session state.
This is already project doctrine; recorded here so the boundary is explicit.

## Migration and compatibility notes

All **accept** candidates are additive-with-defaults: schema v0 documents
remain valid unchanged, which is exactly the versioning policy proposed in
the schema-versioning document (additive minor evolution). The one
candidate with real migration cost (formula allowances) is deferred. A
schema-vNext umbrella issue should batch the accepted candidates into one
implementation contract rather than four separate schema touches.
