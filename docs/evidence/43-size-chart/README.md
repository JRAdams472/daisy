# Size chart (#43) browser evidence

Captured live against the branch dev server with synthetic chart data only — no
real measurements exist in this project. Capture log: `capture-log.json`
(DOM-level facts extracted at each step).

## What the captures prove

1. **`01-size-selector.png`** — the Measurements panel header carries a size
   selector listing the nine chart sizes (8–24). The fresh "Standard size 12"
   profile shows the chart-seeded body: waist 68.0 cm, hip 94.0 cm — exactly
   the registry reference body (size-12 continuity invariant).

2. **`02-created-size-8.png`** — creating a profile with Size 8 seeds waist
   60.0 cm, hip 86.0 cm from chart data — not per-pattern synthetic defaults.

3. **`03-created-size-16.png`** — creating with Size 16 seeds a visibly
   different body (waist 76.0 cm, hip 102.0 cm), proving values come from the
   selected chart entry rather than one fixed default.

4. **`04-size-12-cross-garment.png`** — the acceptance-test property: one
   authoritative meaning per named size across garments. A Size 12 profile
   created on the bodice drives the skirt block with identical values
   (waist 68.0 cm in both capture states — see the capture log's
   `size12WaistBodice` and `size12WaistSkirt`, both "68.0 cm"). The size is
   the body, independent of which garment is open.

## Extracted facts (capture-log.json)

- `sizeOptions`: ["8","10","12","14","16","18","20","22","24"] — the full chart
- `size8Waist` / `size16Waist` / `size12Waist*`: seeded values per size
- `profileCount`: created profiles accumulate in the profile selector

## Negative-case evidence (automated, not visual)

- Unknown size names fail closed listing available sizes — kernel test
  `unknown_size_names_fail_closed_naming_available_sizes` and client test
  `createProfileFromSize` throwing on `"13"`.
- Chart entries missing registry keys, style keys in the chart, implausible
  bodies, out-of-range values, and mixed chart/registry versions are all
  integrity-test failures — `tests/sizechart.rs` (10 tests).
- User overrides after seeding are profile data: the chart is immutable kernel
  data embedded at compile time; edit paths only ever write profile values.
