# Child issues drafted by the CAD modernization discovery (#31)

These were implementation-ready contract **drafts**, each becoming a real
GitHub issue when the user explicitly approved that slice. **All seven are
now implemented and merged** (2026-12):

| draft | issue | PR |
| --- | --- | --- |
| 01 concave seam-allowance fix | #40 | #47 |
| 02 seam-allowance validation contract | #41 | #50 |
| 03 measurement registry v1 | #42 | #48 |
| 04 registry size chart | #43 | #52 |
| 05 schema-vNext piece metadata | #44 | #53 |
| 06 canonical re-expression | #45 | #51 |
| 07 measurement-file import | #46 | #54 |

The drafts below remain as the design record; the issues and their
proof-of-completion comments are the implementation record.

| draft | type | priority rationale |
| --- | --- | --- |
| [01-concave-seam-allowance-fix.md](01-concave-seam-allowance-fix.md) | bug fix | production-critical correctness: allowances eat fabric on concave pieces |
| [02-seam-allowance-validation-contract.md](02-seam-allowance-validation-contract.md) | validation hardening | fail-closed negative cases: negative widths, self-intersection, notch semantics |
| [03-measurement-registry-v1.md](03-measurement-registry-v1.md) | foundation data | ends per-garment default divergence; prerequisite for size chart and any import |
| [04-registry-size-chart.md](04-registry-size-chart.md) | grading data | defines what "size 12" means; depends on 03 |
| [05-schema-vnext-piece-metadata.md](05-schema-vnext-piece-metadata.md) | additive schema evolution | batches the accepted gap-matrix candidates into one schema touch |
| [06-canonical-reexpression-point-refs.md](06-canonical-reexpression-point-refs.md) | migration-quality proof | exercises point()/len() with golden equality; prerequisite evidence for any future expression decisions |
| [07-measurement-file-import.md](07-measurement-file-import.md) | bounded interoperability | only if the user wants it — privacy-stripping measurement import, independent implementation |

Dependencies: 04 depends on 03. 07 depends on 03. Everything else is
independent. 01 has no prerequisites and unblocks honest production output
for any future garment with concave geometry.
