# Fast geometric preview model

This document is the production contract for the N7 fast geometric preview.
It supplements ADR 0004 and the 3D preview megaplan.

## Purpose and limits

The fast geometric preview is an approximate garment visualization. It is not
cloth simulation and it is not physical fit validation. Its roles are:

1. give immediate visual feedback while pattern or measurement inputs change;
2. produce deterministic assembly and topology artifacts for diagnostics;
3. provide an initial placement seed for the later accurate cloth pipeline.

All input, output, fixtures, and evidence use canonical millimetres. Vertical
form coordinates are millimetres above the waist, positive upwards.

## Dress form

The form is generated from the evaluated measurement parameter set. Missing
measurements use deterministic prototype fallbacks so canonical evaluation
fixtures remain self-contained. The principal inputs are:

- `waist`, `hip`, `bust`, and `neckSize` circumferences;
- `hipDepth`, `backWaistLength`, `armscyeDepth`, and `skirtLength` vertical
  measurements.

Values must be finite, positive, and no larger than 5,000 mm. Invalid values
produce validation errors rather than NaN geometry or unbounded meshes.

The form consists of these levels in vertical order:

1. lower form;
2. hip;
3. waist;
4. bust;
5. shoulder;
6. neck.

Each horizontal section is an ellipse with a fixed depth-to-width ratio of
0.72. Circumference interpolates linearly between adjacent levels. The current
form is symmetric and does not model posture, asymmetric bodies, tissue
compression, shoulder slope, or individual surface landmarks. It is adequate
as a visualization reference and as the seed-generation body for N7. The
accurate cloth phase owns the stricter solid-collision contract.

## Assembly inference

Assembly is inferred from schema roles only. Entity names are not semantic
inputs. A previewable canonical garment has:

- one piece with evaluated `centre-back` boundary geometry;
- one piece with evaluated `centre-front` boundary geometry;
- usable `side-seam` geometry on both pieces;
- usable `shoulder` geometry on both pieces when armscye or shoulder roles
  identify the garment as a torso garment.

Multiple centre-back or centre-front pieces make assembly ambiguous and fail
validation. Pieces without those centre roles are ignored by the canonical
preview rather than being projected into a false position. A garment with no
usable centre pair fails cleanly.

## Dart handling

Dart intake legs are paired by connectivity because segment direction is not
reliable authoring metadata. Reversed leg orientation is therefore supported.
Each paired intake must have exactly one connected `dartFolds` segment. The
fold segment identifies the dart fold line and its non-tip endpoint is checked
against the crosswise midpoint of the intake roots. Malformed, missing,
zero-length, unpaired, ambiguously shared, off-centre, non-finite, or
overlapping dart metadata fails validation.

Fast mode removes dart intake in the crosswise projection coordinate. This is
an approximation. It does not model the rotation, bending, or volume change
produced by real dart closure. The fold line is therefore validation and
future cloth-topology metadata in this mode, not a physical rotation axis.
Inside each intake interval the coordinate mapping preserves at most 0.001 mm
of numerical width. That value prevents zero-area cells in the rectangular
preview mesh without changing the visible millimetre-scale silhouette.

## Projection and seam constraint

Pieces are parameterized in centre-line-relative horizontal coordinates and
flat-pattern vertical coordinates. The projection distributes sewn piece width
around the measurement-driven form section at the corresponding height. A
single reference ease ratio is computed near the bust when available, otherwise
near the hip. Neckline and armscye openings do not act as body circumference.

Side seams coincide closely because both mates use the same width model. The
same is not true for shoulders: the shoulder-neck region is not represented
correctly by independent horizontal sections. Fast mode therefore applies a
deterministic shoulder-alignment displacement field near the shoulder seam.
The correction moves the back and front seam samples to their midpoint and
fades with distance from the seam.

This correction is part of the approximate model. Diagnostics must report:

- pre-constraint mean and maximum seam separation;
- post-constraint mean and maximum seam separation;
- mean and maximum applied correction for back and front pieces;
- sample count, seam kind, side, radius, width-model samples, and piece
  triangle counts.

A large correction is evidence that the projection is approximate. It must not
be hidden or described as cloth behavior.

## Mesh and payload bounds

Default tessellation is a 32 by 32 grid per piece instance with 32 seam
samples. Options are bounded:

- grid rows and columns: 2 through 64;
- seam samples: 2 through 256;
- form arc steps: 8 through 2048;
- form ring steps: 8 through 256;
- shoulder alignment radius: 1 through 500 mm, finite only.

Excessively large or invalid tessellation settings fail validation before
allocation. The JSON work boundary rejects responses larger than the shared
4 MB kernel payload limit.

Preview meshes are validated for finite vertices, in-range triangle indices,
and non-zero triangle area. Mirrored instances use opposite horizontal signs
and otherwise identical positions and triangle topology.

## Evidence regeneration

Synthetic evidence and golden fixtures use only the standard size12 and
large24 profiles. They contain no personal measurements or project content.

Commands:

```sh
cargo run --release -p pattern-kernel --bin preview_evidence -- target/preview-evidence
python tools/render_preview.py target/preview-evidence target/preview-evidence/renders
python tools/generate_preview_fixtures.py target/preview-evidence rust/crates/pattern-kernel/tests/preview_fixtures
```

After building the wasm kernel:

```sh
node tools/benchmark-preview-wasm.mjs target/preview-evidence/wasm-timing.json
node tools/compare-preview-parity.mjs target/preview-evidence target/preview-evidence/native-wasm-parity.json
```

The fast-mode performance acceptance budget is 500 ms per canonical
garment/profile case in release wasm32, including response serialization. The
native/wasm numeric comparison tolerance is 1e-6 mm for preview geometry.
