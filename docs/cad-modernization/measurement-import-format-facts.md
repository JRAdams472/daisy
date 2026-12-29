# Measurement-file import — format research summary

> Implementation step 1 of issue #46. **Facts only.** This document records
> publicly documented structural facts about the external measurement-file
> format sufficient for an independent implementation. No code, schema text,
> fixtures, translations, or corpus material from the copyleft-licensed
> pattern-CAD ecosystem is copied into this repository; the parser in
> `rust/crates/pattern-kernel/src/measurement_import.rs` is written from
> these facts alone. Measurement identifiers are facts (functional
> vocabulary), not copyrightable expression; even so, only the handful of
> identifiers needed for registry mapping appear here.

## Sources of facts

- Public user/wiki documentation of the measurement-file workflow.
- Publicly indexed API documentation describing element/attribute vocabulary.
- A publicly documented `.vit` example in third-party format documentation.

No source files, XSD schema text, or corpus fixtures were copied; element
and attribute names cited here are functional facts required for
interoperation.

## Structural facts — individual measurement files (.vit)

- XML document whose root element is `vit`.
- Child elements include: `version` (format version string), `read-only`,
  `notes` (free text), `unit` (one of `mm`, `cm`, `inch`), `pm_system`
  (numeric patternmaking-system identifier), `personal`, and
  `body-measurements`.
- `personal` carries personal metadata as child elements: `family-name`,
  `given-name`, `birth-date`, `gender`, `email`. This is exactly the data
  class the import must strip.
- `body-measurements` carries measurement entries as empty `m` elements
  with attributes:
  - `name` — measurement identifier, snake_case (e.g. `waist_circ`);
    user-defined custom entries are prefixed with `@`.
  - `value` — either a numeric literal in the file's declared unit, or a
    formula expression referencing other measurements
    (e.g. `(hip_circ - hip_arc_f)`).
  - optional `full_name` and `description` — free-form user-entered
    labels, also personal metadata class.

## Structural facts — multisize measurement files (.vst)

- Same overall container shape, root element `vst`, with additional
  dimension machinery (`size`/`height` bases with per-measurement
  `size_increase`/`height_increase` grading attributes).
- A multisize file encodes a grading table, not one body. Mapping it onto
  a single Daisy measurement profile would require choosing a size — a
  semantic decision the import boundary must not make silently.

## Scope decisions derived from the facts

1. **`.vit` individual files are in scope.** They map naturally onto one
   measurement profile.
2. **`.vst` multisize files are recognized and rejected** with a
   controlled diagnostic naming the reason — never silently misinterpreted
   as individual measurements.
3. **Numeric literal values only.** Formula-valued entries are not
   evaluated at the import boundary (they can reference arbitrary other
   entries and express the external formula language); they are listed in
   the deterministic unsupported report, never silently dropped.
4. **`@`-prefixed custom entries** are user-defined names outside the
   registry vocabulary; they are reported as unmappable, never dropped.
5. **Units are file-global** (`unit` element): `mm`, `cm`, or `inch`.
   Conversion to canonical millimetres happens once at the boundary
   (cm ×10, inch ×25.4). A missing or unknown unit fails closed — there
   is no per-entry unit, so mixed-unit ambiguity cannot arise inside one
   file, and ambiguity across files is impossible because each import is
   one file.
6. **Stripping is structural, not selective**: the importer reads only
   `unit` and the `name`/`value` attributes of `m` elements inside
   `body-measurements`. Everything else in the file — the entire
   `personal` subtree, `notes`, `full_name`/`description` attributes, and
   any element the importer does not know — is never read into the
   profile model, never stored, never logged. Stripping is not optional
   because there is no code path that carries it.

## Registry mapping (alias-table additions)

The following external identifiers are appended to the registry `v1`
alias lists (append-only, per the registry decision). Only mappings whose
semantics are unambiguous are added; everything else lands in the
unsupported report by design.

| external identifier | registry key | basis |
| --- | --- | --- |
| `waist_circ` | `waist` | waist circumference, direct semantic match |
| `hip_circ` | `hip` | hip circumference, direct match |
| `bust_circ` | `bust` | bust circumference, direct match |
| `neck_circ` | `neckSize` | neck circumference, direct match |
| `shoulder_length` | `shoulder` | shoulder length, direct match |
| `neck_back_to_waist_b` | `backWaistLength` | nape-to-waist back length, direct match |
| `neck_back_to_highbust_b` | `armscyeDepth` | documented successor of the identifier literally named `scye_depth` |
| `leg_waist_side_to_floor` | `waistToFloor` | waist-side-to-floor length = outseam, direct match |

Deliberately unmapped examples: `highhip_circ` (a different circumference
than hip), `waist_to_hip_side` (surface length, not vertical depth),
`crotch_length`/`rise_length_*` (rise semantics differ across systems),
`arm_shoulder_tip_to_wrist_bent` (bent-arm sleeve length vs Daisy's sleeve
semantics). These are reported as unsupported rather than guessed — the
alias table can be extended whenever a mapping is established with
confidence.
