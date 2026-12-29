# Measurement registry, profiles, and grading — decision document

> Workstream 1 of the CAD modernization discovery (#31). Status: **partially
> implemented** — the measurement registry (#42) and the registry-owned
> standard size chart (#43, option D phased) are merged; grading expressions
> remain future work. All values are synthetic.

## 1. Why a registry at all

Measurement keys today are whatever each pattern declares as `kind: body`
parameters. Three canonical garments already expose the failure modes:

- **the same measurement has different defaults per garment**: `hip` is
  960 (skirt), 920 (bodice), 940 (trouser); `waist` happens to agree at
  680. A person is not three different hips — the discrepancy exists
  because each block was transcribed with its own reference body, and
  nothing reconciles them.
- **no human-readable names or measuring instructions** exist anywhere;
  the client renders raw keys (`armscyeDepth`) in the UI.
- **validation ranges are almost absent**: only 2 of 18 canonical body
  parameters declare `minMm`/`maxMm`. Profile validation can warn about
  proportions (`hip` smaller than `waist`) but has no per-measurement
  plausible ranges to check against.
- **classification drift**: `standHeight` (collar stand height — a
  construction choice, not a body measurement) is declared `kind: body`;
  `sleeveLength` is genuinely a body measurement but sits next to it with
  no distinction.
- **no aliases**: a made-to-measure import or a future size chart cannot
  map external names onto Daisy keys without hard-coding.

A registry is the authoritative, garment-independent definition of what
Daisy means by each body measurement. Patterns *reference* registry keys;
they do not redefine them.

## 2. Proposed registry entry shape

```jsonc
{
  "key": "hip",                      // stable machine key, snakeless camelCase
  "name": "Hip",                     // human-readable, localizable later
  "instruction": "Horizontal circumference at the fullest point of the seat, tape level.",
  "region": "lower-torso",           // body region for grouping/UI
  "dimension": "circumference",      // circumference | width | length | depth | height | dimensionless
  "unit": "mm",                      // canonical; dimensionless entries omit
  "syntheticDefaultMm": 940,         // fixture value — the reconciled size-12 reference
  "plausibleRangeMm": [700, 1800],   // validation range for profiles (not hard limits)
  "aliases": {                       // versioned import mappings, added never mutated
    "v1": ["hipCircumference", "seat"]
  }
}
```

Properties of the design:

- **keys are stable forever**; corrections happen through versioned alias
  lists, never by renaming. Aliases are append-only per schema-version so
  old imports keep working.
- **`syntheticDefaultMm` is one reconciled reference body** across all
  garments — ending the per-garment default divergence. Patterns keep
  their own `defaultMm` only as an authoring fallback; the registry value
  is what profile creation uses.
- **plausible ranges are warnings, not hard limits** — bodies vary beyond
  any range; validation severity stays `warning` except for physically
  impossible values (non-positive, non-finite) which remain errors.
- **dimension kind** drives display formatting, unit conversion at
  boundaries, and catches dimensionless/length confusion (`sizeIndex` is
  `dimensionless`; lengths are never unit-converted internally).

## 3. Minimum registry for canonical garments

Exactly the 18 keys the canonical patterns already use — no broader
expansion until a concrete garment requires it:

| key | region | dimension | synthetic default (mm) |
| --- | --- | --- | --- |
| waist | torso | circumference | 680 |
| hip | lower-torso | circumference | 940 (reconciled) |
| hipDepth | lower-torso | length | 206 |
| bust | torso | circumference | 880 |
| chest | torso | width | 324 |
| backWidth | torso | width | 344 |
| neckSize | neck | circumference | 370 |
| shoulder | torso | length | 122.5 |
| armscyeDepth | torso | depth | 210 |
| backWaistLength | torso | length | 410 |
| sleeveLength | arm | length | 585 |
| bodyRise | lower-torso | length | 280 |
| waistToFloor | leg | length | 1040 |
| trouserBottom | leg | width | 220 |
| skirtLength | garment-preference | length | 600 |
| dart | torso | length | 70 |
| sizeIndex | — | dimensionless | 12 |

`skirtLength` and `dart` are arguably garment-preference/construction
values rather than body measurements — the registry should mark them as
such (a `bodyData: false` flag or a separate preference section) rather
than pretend they are body data. `standHeight` moves to construction
parameters where it belongs. This classification cleanup is part of the
minimum registry work.

## 4. Ownership boundaries — no second source of truth

The registry is **data, not schema**: it lives as a versioned JSON
document (`data/measurement-registry-v1.json`) embedded in the kernel
crate and shipped to the client through the existing wasm boundary.

- **schema** stays silent about measurements — parameters reference keys,
  nothing more. No schema change is required for the registry itself.
- **kernel** owns registry validation (key existence, dimension kind,
  range checks) so server-side validation gets it for free.
- **client** consumes names/instructions/regions for UI; it does not
  define its own measurement metadata.
- **server** stores profiles as opaque key→value maps validated against
  the registry at write time.
- the registry document is versioned as a whole (`registryVersion`);
  generated TypeScript types describe the *shape*, while the entries
  remain data — so adding a measurement does not require a schema release.

## 5. Privacy classification of profile fields

Profiles today are `id`, `name`, `values`, optional `notes`. Import of
external measurement files (a future, separate decision — see the
interoperability document) may carry names, birth dates, sex, contact
details, free-form labels. Proposed classification:

| field class | examples | handling |
| --- | --- | --- |
| measurement values | the registry keys | sensitive personal data — never logged, never in evidence, synthetic fixtures only; stored locally/server-side per existing rules |
| user-chosen labels | profile `name`, `notes` | sensitive free-form — same handling; never required |
| personal metadata in imports | birth dates, sex, email, phone, customer ids | **stripped at the import boundary, never stored** — Daisy has no use for them; stripping is the documented default with no opt-in |
| technical metadata | units, source format version, measurement date | non-sensitive; may be retained as provenance if the user keeps it |

The stripping rule is deliberately strict: it is easier to relax later
with explicit user approval than to un-leak stored personal metadata.

## 6. Grading and size charts — the decision

### Where we are

`sizeIndex` is a dimensionless body parameter; banded constants are
derived parameters using nested `select(sizeIndex > 20, …)` expressions.
This works — the bodice already ships it — and has real virtues: banding
lives in the pattern definition, evaluates lazily, needs no new machinery.
Its costs:

- band tables are unreadable as nested selects and error-prone to author;
- sizes are a single integer axis — no height/width second axis, no
  explicit per-size measurement sets (a size chart), so "size 12" means
  only what each parameter default says it means;
- there is no way to express "the standard size chart" as data shared
  across patterns — each pattern re-encodes its own banding.

### Options compared

| model | strengths | costs |
| --- | --- | --- |
| A. status quo: `sizeIndex` + nested select | zero new machinery; total evaluation unchanged; already proven in canonical bodice | unreadable multi-band tables; no shared size chart; single-axis |
| B. explicit size-chart tables as pattern data | charts are data: reviewable, shareable, diffable; multi-axis naturally; grading rules become table lookups | needs a table-lookup expression form or op; chart/pattern synchronization is a new validation surface; migration of existing select banding |
| C. size/height increment systems (per-measurement increments between sizes) | compact; matches drafting-tradition grading practice; composes with made-to-measure | increments are linear approximations that fail at range ends; still needs anchor sizes; yet another representation to validate |
| D. hybrid: registry-owned standard size chart + pattern chooses table reference or inline select | canonical garments share one chart; authoring keeps escape hatch; made-to-measure unaffected (profiles set values directly) | most machinery: registry chart + lookup semantics + migration path |

### Recommendation: D, phased, with A as the permanent floor

1. **Keep `select` banding forever** — it is the escape hatch and the
   migration floor. Nothing in the expression language needs to change
   for phase 1.
2. **Add a registry-owned standard size chart** (data, like the registry
   itself): for each named size, a full set of registry measurement
   values. This is what "size 12" *means* — today it means nothing
   consistent across garments. The chart is synthetic-fixture-compatible
   and small (the project is made-to-measure-first).
3. **Profile creation from a size** becomes a chart lookup in the
   client/kernel — no expression change at all. `sizeIndex` remains for
   banded construction constants, now indexing the shared chart.
4. **Only if canonical authoring proves the need** (workstream 4 audit):
   a `sizeTable(chart, measurement)` expression function — deferred,
   because nested select already expresses it and the proof obligation
   for new expression forms is deliberately high.

Rejected: pure C (increment systems) — linear-increment grading is a
drafting-table convenience that produces measurably wrong bodies at the
range ends; tables state sizes honestly. Rejected: B-alone — without a
shared chart, tables per pattern multiply synchronization failures.

Migration: existing canonical patterns keep their select banding
unchanged; the chart is additive data. No schema change in phase 1–3 —
the chart is registry data, not schema. This is deliberately the smallest
decision that ends the "size 12 means nothing" problem.

## 7. What this decision does NOT do

No measurement-file import, no UI redesign, no schema change, no new
expression forms, no broadening beyond the 18 canonical keys. Each is a
separate child-issue decision with its own proof obligations.
