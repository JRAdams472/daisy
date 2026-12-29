# Evidence — #46 measurement-file import with privacy stripping

Browser evidence captured against the local dev server, importing the
synthetic fixture `data/measurements/samples/synthetic-demo.vit` (written
from scratch for this purpose — not copied from any external corpus)
through the real hidden file input via CDP file injection. All personal
metadata in the fixture is fictional placeholder text exercising the
stripping boundary.

## Captures

### `01-import-button.png`

The measurements panel before import, showing the honestly labeled
**Import measurements file** button alongside the pre-existing Daisy-native
profile Import/Export — the two flows are visually distinct, and nothing is
labeled "import pattern".

### `02-import-report.png`

The deterministic import report after importing the synthetic fixture:

- **"Imported 8 of 11 measurements into a new profile. Personal metadata in
  the file is stripped at import and never stored."**
- **"Unsupported entries (3) — reported, never silently dropped"** listing
  all three unmappable entries in document order with reasons:
  `highhip_circ` (not in the registry alias table — deliberately unmapped,
  see `measurement-import-format-facts.md`), `waist_arc_f` (formula value,
  never evaluated at import), `@fictional_custom` (user-defined custom
  measurement outside the registry vocabulary).
- Below the report, the pattern-contextual warnings that imported-but-unused
  keys carry (registry-driven validation surfacing honestly).

### `03-imported-profile-values.png`

The imported profile driving real geometry: the skirt block re-evaluates
against the imported body. Measurement rows show registry human names with
unit conversion proven end-to-end — the file's `waist_circ` of 70 **cm**
arrives as "Waist circumference 70.0 cm" (canonical millimetres internally),
hip 96.0 cm, bust 90.0 cm, shoulder 12.5 cm, waist-to-floor 103.0 cm.
`Hip depth` and `Skirt length` rows remain empty because the file carries
no mappable entries for them — absence is honest, not zero-filled.

## Stripping proof

The capture script asserts programmatically that none of the fixture's
fictional personal metadata fragments (`Fictionalfamily`, `Fictionalperson`,
`1985-05-05`, `fictional@example.invalid`, `Fictional private label`,
`Fictional private description`, `Fictional notes field`) appear anywhere in
the rendered DOM — zero leaked fragments. The kernel test suite additionally
proves none survive into the serialized import result model
(`personal_metadata_never_enters_the_result_model`).

## Negative-case verification

`rust/crates/pattern-kernel/tests/measurement_import.rs` — 21 tests covering
malformed XML, non-XML input, multisize rejection, unknown roots,
missing/unknown units, oversized input, excessive entry counts, deep nesting
(controlled error, including a 20,000-level probe that previously
stack-overflowed the parser — the lexical depth pre-scan runs before
parsing), negative/zero rejection, formula values, custom measurements,
unknown keys, duplicate resolution, document-order determinism, and
entries outside `body-measurements` never being read.
