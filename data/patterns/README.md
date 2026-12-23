# Canonical pattern definitions

This directory contains hand-authored pattern-schema-v0 JSON for Daisy's canonical base blocks.

- `skirt.json` — basic skirt block
- `bodice.json` — close-fitting bodice block
- `trouser.json` — basic trouser block

These are canonical pattern assets, not generated oracle snapshots. They are evaluated by the portable Rust `pattern-kernel` in integration tests and must reproduce the committed Matilda v1 golden fixtures within fixture tolerance. Daisy tests compile these files with `include_str!`; they do not invoke TypeScript, Node, or the Matilda repository.

Measurement defaults are synthetic standard test values, not personal measurements. Construction constants and derived quantities are schema parameters. Bodice and trouser size-band behavior is live schema data driven by `sizeIndex` and `select()` expressions.

Point names intentionally preserve the construction labels used by the verified v1 drafts, including numbered labels where those numbers are the drafting notation. Segment and curve names are semantic, stable, author-chosen names rather than generated entity ids. Role tags carry the semantic meaning needed by future operations.

Piece boundaries use ordered inline point spans because boundary edges are directed and schema v0 has no reverse flag. Named segments and curves remain present for semantic identity, measurement, validation, and future operation targeting.
