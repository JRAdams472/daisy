# Op library reference (v1 port)

Daisy's platform ops are invoked from a definition's `ops[]` array by kind
and params. Implementations are platform releases; expansion is kernel-side
and data-only (ADR 0003). Ops compose in array order: each op consumes the
definition produced by the ones before it.

All dimensions are millimetres. Unknown parameter keys, wrong types,
non-finite numbers, and magnitudes above 100000 mm are validation errors.
Ops are roles-targeted: if an op cannot find its required role targets in
the input definition, it is a no-op. Definitions must carry the roles
listed under each op for that op to apply.

## shiftPoints

Moves targeted points by a fixed offset.

| Param | Type | Required | Meaning |
|---|---|---|---|
| `pieces` | string[] | yes | piece ids to target |
| `pointRoles` | string[] | yes | roles of points to move |
| `dxMm` | number | yes | horizontal offset |
| `dyMm` | number | yes | vertical offset |

Every point in a targeted piece carrying any of the listed roles is
shifted; points shared with untargeted pieces are copied so the shift does
not leak across pieces. Curves and segments referencing moved points
follow automatically because they reference points by name.

## bodiceWaistDarts

No parameters. Inserts waist-dart geometry into the bodice Back and Front
pieces, driven by the `dart` measurement parameter. Requires bodice waist
roles (`waistline`) and the bodice piece structure produced by the canonical
bodice definition. Dart folds are registered in piece `dartFolds` markings.

## sleeve

Builds the sleeve piece from the bodice armscye.

| Param | Type | Required | Meaning |
|---|---|---|---|
| `sizeIndex` | number | no | size index override; defaults to the definition's `sizeIndex` parameter |

Requires bodice armscye points and edges with the `armscye` role on both
Back and Front, plus the `sleeveLength` parameter. Adds a new `Sleeve`
piece.

## neckline

Redraws the bodice neckline.

| Param | Type | Required | Meaning |
|---|---|---|---|
| `frontDropMm` | number | yes | front neck depth below the neck point |
| `backDropMm` | number | yes | back neck depth |
| `frontWidthMm` | number | yes | front neck half-width |
| `backWidthMm` | number | yes | back neck half-width |
| `style` | string | no | `curve` (default) or `v` |

Widths are clamped to the dart-root clearances so the redrawn neck cannot
cut across dart geometry. `v` style replaces the front neck curve with a
straight two-point inline edge; `curve` uses a control point. Back width
shifts along the shoulder direction, normalized by `(shoulder + 10)`.
Requires `neckline` and shoulder roles on Back and Front bodice pieces.

## standCollar

No parameters. Drafts a stand-collar piece from the redrawn neckline,
using the `standHeight` construction parameter. Requires the neckline edges
produced by the bodice block (typically after `neckline`). Adds a collar
piece with centre-back roles.

## flatCollar

Drafts a flat collar piece.

| Param | Type | Required | Meaning |
|---|---|---|---|
| `overlapMm` | number | yes | overlap past centre front |
| `cbWidthMm` | number | yes | collar width at centre back |
| `cfWidthMm` | number | yes | collar width at centre front |

Requires neckline roles as for `standCollar`.

## ruffle

Generates a gathered ruffle strip from a piece's hem edge.

| Param | Type | Required | Meaning |
|---|---|---|---|
| `piece` | string | yes | target piece id (for example `Back`) |
| `fullness` | number | yes | gathering ratio relative to hem length |
| `depthMm` | number | yes | ruffle depth |

Requires a unique edge whose points all carry the `hem` role in the target
piece. Because `boxPleat` fragments the hem into multiple edges, apply
`ruffle` before `boxPleat` on the same piece. Adds a new ruffle piece
rather than modifying the target.

## slit

Cuts a centre slit with a trapezoid underlay into a skirt piece.

| Param | Type | Required | Meaning |
|---|---|---|---|
| `piece` | string | no | target piece id, default `Back` |
| `slitDepthMm` | number | yes | slit opening height above the hem |
| `pleatDepthMm` | number | yes | underlay depth |

Requires a straight vertical centre edge whose endpoints share
`centre-back` or `centre-front` roles with the lower endpoint carrying the
`hem` role, plus a hem edge adjacent to that endpoint. The centre edge is
replaced by the slit opening, underlay detour points `S0`/`S1`/`S2`, and a
fold diagonal registered in `dartFolds`. Slit detects the hem through
point roles plus boundary adjacency, so it still applies after `boxPleat`
has fragmented the hem edge.

## boxPleat

Inserts a box pleat into a piece at a horizontal position.

| Param | Type | Required | Meaning |
|---|---|---|---|
| `piece` | string | no | target piece id, default `Back` |
| `positionMm` | number | yes | horizontal position of the slash line |
| `underlayMm` | number | yes | underlay width; total inserted width is 4x this value |
| `stitchDownMm` | number | yes | stitch-down depth from the top edge |

Requires exactly two boundary edges crossing the vertical slash line: one
top edge and one hem edge. Curve edges are split at interpolated positions
with baked literal coordinates; straight edges split parametrically. The
inserted pleat produces four fold lines registered in piece markings.
Split points inherit the roles of the edges they split, so later ops can
still target `hem`/`waistline` semantics through adjacency.

## Composition notes

- Order is significant. `slit` then `boxPleat` and `boxPleat` then `slit`
  both produce valid deterministic output, but they are different garments.
- Apply `ruffle` before `boxPleat` when both target the same piece: the
  ruffle needs a contiguous hem edge.
- `shiftPoints` composes cumulatively: repeated applications add offsets.
- Op output on `layer-op-{n}-{kind}` layers is input to later ops, so
  generated pieces (for example `sleeve`'s output) can feed later ops
  (for example `ruffle`).
