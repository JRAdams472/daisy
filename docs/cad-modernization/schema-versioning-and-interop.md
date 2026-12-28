# Schema versioning, migration, and interoperability governance

> Workstream 5 of the CAD modernization discovery (#31). Status: **policy
> proposal for user decision**. Written *before* schema vNext exists,
> deliberately: versioning policy designed in the presence of a migration
> is designed too late.

## 1. Versioning policy

### Version identity and compatibility classes

`schemaVersion` is a single integer (currently 1). Evolution classifies
into three kinds:

- **additive minor evolution** — new optional fields with defaults, new
  enum variants that old readers can ignore safely. Documents written by
  older versions remain valid unchanged; newer documents read by older
  kernels either work (if the new features are unused) or fail closed
  with a controlled unsupported-version/feature diagnostic. The piece
  metadata candidates accepted in the gap matrix are all in this class.
- **breaking major evolution** — changed semantics of existing fields,
  removed fields, required new fields. Requires a `schemaVersion` bump
  and a migration chain. Nothing currently proposed requires this.
- **data-version evolution** — the measurement registry and size chart
  version independently as data (`registryVersion`); they never require
  schema migration because they are not schema.

Rule: **prefer additive minor evolution always**; a breaking change must
be justified against the migration cost in its own ADR with explicit user
approval — same bar as any locked-decision change.

### Supported-version matrix and migration chains

- The kernel supports the current version and all prior versions through
  explicit, tested migration functions `migrate_vN_to_vN+1` chained in
  sequence. No version is ever dropped while user data in that version
  exists — and since Daisy stores user patterns server-side, that means
  migrations are permanent infrastructure, not temporary scaffolding.
- Every migration step gets **golden fixtures**: pairs of
  before/after documents covering every affected construct, plus at
  least one fixture exercising the untouched 90% so non-interference is
  proven, not assumed.
- Migration is **lossless or loudly lossy**: if any construct cannot be
  represented in the new version, migration fails closed with a
  diagnostic naming the construct — silent dropping is a defect class of
  its own.
- Mixed-version client/server behavior: the server validates against its
  kernel's supported versions; a client holding a newer document than
  the server understands receives a controlled unsupported-version error,
  never a corrupted-downgrade save. The client never migrates documents
  itself — migration is kernel-owned so it is server-side reproducible.

### Rollback and backup expectations

- Server-side migrations run as data transformations with the pre-migration
  document retained (storage is cheap; patterns are small). Rollback =
  restoring the retained document, not inverse migration — inverse
  migrations are never written because they double the correctness surface.
- Golden fixtures for rollback are unnecessary by construction: the
  original bytes are the fixture.

### Generated-binding freshness

Existing discipline carries forward unchanged: schema types in Rust are
the single source of truth, `ts-rs` bindings regenerate in CI, drift
fails the build. One addition when versions pluralize: bindings are
generated for **all supported versions** in versioned modules
(`v1/`, `v2/`, …) so client code can handle migration chains explicitly.

### What belongs in durable pattern data vs application state

Durable: construction geometry, formulas, parameters, pieces and their
production metadata, semantic roles, ops invocations, provenance.
Application/session state — layer visibility toggles, selection, camera,
label positions, undo history — is never pattern data. Project documents
may carry per-user view state separately from the canonical pattern, but
canonical shared patterns contain only durable meaning. This was already
doctrine; the versioning context makes it load-bearing: session state
must never trigger a schema migration.

## 2. Interoperability decision

### The question

Whether external CAD pattern-file interoperability (the reviewed
copyleft-licensed pattern-CAD format and its measurement files) is a
Daisy product goal at all, and if so in which form.

### Facts established in the discovery issue and prior art review

- The reviewed format encodes a low-level construction graph (~25 distinct
  point constructor types in a 50-file corpus plus curves, arcs, movement,
  rotation, mirroring); Daisy's model is higher-level semantic ops plus
  free-form construction. Semantic translation is a large independent
  project, not a feature.
- The permissively licensed importer prior art demonstrates flattened
  fixed-geometry import is feasible but loses formulas, notches, internal
  paths, labels, and rare tools — i.e. it produces a dead geometric copy
  of a living parametric document.
- Measurement files carry highly personal metadata (names, birth dates,
  notes) alongside the measurements themselves.
- The primary reviewed application is copyleft; no code, corpus, schema
  text, translations, or fixtures may be copied into Daisy.

### Decision options assessed

| option | value | cost/risk |
| --- | --- | --- |
| no import | zero cost; focus stays on Daisy-native authoring | users with existing pattern libraries cannot migrate them |
| flattened fixed-geometry import | unblocks "I have a library of .val files" at geometric level | semantically dishonest if sold as import — the result is a non-parametric tracing, not a Daisy pattern; support burden of user disappointment |
| semantic parametric translation | the only honest full import | a multi-month independent project with its own research risk; distracts from the canonical roadmap |
| export-only | lets users take Daisy patterns elsewhere | near-zero demand evidence; flatters interoperability without user pull |
| measurement-file import | real user value: reuse measured bodies across tools | small bounded scope; privacy stripping mandatory |

### Recommendation

1. **Pattern-file import: deferred decision, leaning no.** There is no
   demonstrated user demand in the project today, flattened import is
   semantically dishonest, and semantic translation is a research project
   that should only ever be approved as its own milestone with evidence
   of demand. Record this as a deliberate deferral, not an oversight:
   if interoperability is ever approved, the only honest form is
   semantic translation, independently written in Daisy terms, after
   licensing/architecture review.
2. **Measurement-file import: accepted as a child-issue candidate**, because
   it is small, bounded, genuinely useful, and privacy-manageable:
   parse externally-produced measurement files, strip all non-measurement
   personal metadata at the boundary (per the privacy classification in
   the registry decision), map values onto registry keys through the
   versioned alias table, convert units explicitly at the boundary with
   fail-closed ambiguity, and report unsupported measurement keys
   deterministically. The child contract must include licensing review
   confirmation (independent implementation, format facts only), negative
   cases (malformed XML/JSON, unknown units, missing measurements,
   oversized files), and the guarantee that imported data never becomes
   trusted input beyond validated numeric ranges.
3. **Export: rejected for now** — no demand evidence; revisitable whenever
   a user actually asks.

If any import is ever implemented it must be labeled honestly in the UI:
measurement import is "import measurements", never "import pattern";
flattened geometry, if it ever exists, is labeled as non-parametric.

## 3. Consequences for the child issues

- The accepted piece-metadata candidates are additive minor evolution —
  one umbrella schema-vNext issue, no migration needed, bindings refresh
  only.
- The measurement registry and size chart are data-versioned artifacts,
  not schema — independent of this policy's migration machinery but
  consumers of its fail-closed philosophy.
- Measurement-file import, if approved, is a standalone contract with
  the privacy and determinism requirements above — never bundled into
  schema work.
