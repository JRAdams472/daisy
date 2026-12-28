# Measurement registry v1 — browser evidence (#42)

Captured with `clients/web/scripts/capture-registry-evidence.mjs` against a
local dev server (headless Chrome over CDP). All measurement values are the
synthetic registry reference body or deliberately bogus synthetic keys — no
real personal measurements exist in this project.

## Captures

- `01-measurement-panel-registry.png` — fresh-state measurement panel on the
  default skirt block. Registry-driven human names replace raw keys
  ("Hip circumference" not `hip`), the unified reconciled hip default shows
  **94.0 cm** (the pre-registry divergence was 960/920/940 across garments),
  and `skirtLength` carries the **pref** tag marking it as a garment
  preference rather than body data.
- `02-bodice-measurement-panel.png` — bodice block measurement panel. The
  construction-reclassified `standHeight` does **not** appear as a
  measurement row in a fresh profile (verified programmatically:
  `bodiceHasStandHeight: false` in `capture-log.json`).
- `03-validation-warnings.png` — validation warnings negative case. A seeded
  synthetic profile carrying keys the active bodice pattern does not consume
  surfaces per-row **unused** tags plus warning messages at the panel foot:
  `waistToKnee`, `skirtLength`, `dartStrength`, and `bogusUnregisteredKey`
  are each flagged as not used by this pattern. Unregistered keys render
  with their raw key label (no registry entry), while registered keys show
  human names — visible side by side in one panel.

## DOM facts

`capture-log.json` records the extracted label text, measuring-instruction
tooltips (`title` attributes), values, kind tags, and warning strings for
each state — evidence that instructions reach the UI, not just names.

## Notes

- Measuring instructions are exposed as `title` tooltips on each row label;
  they do not appear in static screenshots but are recorded per-row in
  `capture-log.json`.
- The seeded profile intentionally uses invented keys (`dartStrength`,
  `waistToKnee`, `bogusUnregisteredKey`) to exercise the unused-key warning
  path; the canonical bodice dart key is `dart`, visible as "Dart strength"
  with a pref tag in the same capture.
- Reproduce: start the dev server (`npm run dev` in `clients/web`), then run
  `node scripts/capture-registry-evidence.mjs` from `clients/web`.
