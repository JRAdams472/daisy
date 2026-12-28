# Child issues drafted by the CAD modernization discovery (#31)

These are implementation-ready contract **drafts**. None of them is approved
work: each becomes a real GitHub issue only when the user explicitly approves
that slice. They are single-contract issues with scope, steps, negative
cases, acceptance, and conformance, per the ticket-contract skill.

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
