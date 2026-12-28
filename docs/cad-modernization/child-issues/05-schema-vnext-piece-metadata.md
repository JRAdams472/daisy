# Draft child issue: schema-vNext piece metadata umbrella

> Drafted by discovery #31 · not approved until created as a real issue

## Scope

One batched additive-minor schema evolution covering the **accept**
verdicts from `docs/cad-modernization/piece-metadata-gap-matrix.md`:

1. richer notch geometry: optional depth/angle/width fields on `Notch`,
   defaults exactly matching current print constants;
2. internal construction/marking paths: piece-owned references to
   segments/curves with a style enum (placement line, buttonhole,
   topstitching, fold guide), printed inside pieces and traveling with
   them in print packing;
3. cut-on-fold semantics: fold edge designation with automatic
   no-allowance on the fold edge and fold marking in print;
4. piece labels: sewist-facing text inside the piece (name, cut quantity,
   size/date templating bounded and explicit);
5. reverse-traversal flag on entity edge references, restoring entity
   identity for `len()` targets and entity naming that inline spans lose.

All additive-with-defaults: schema v0 documents remain valid unchanged
(additive minor evolution per the versioning policy; no migration chain
required). Bindings regenerate per existing discipline.

## Implementation steps

1. Amend `docs/pattern-schema-v0.md` with exact field definitions and
   print semantics before coding — schema-document-first.
2. Schema types + ts-rs bindings + validation.
3. Print pipeline rendering for each feature with golden evidence.
4. Cut-on-fold interaction with cloth assembly documented (fold edges are
   the mirror-closure lines N9 simulates; no solver change in this issue).
5. Migration-proof tests: every existing canonical fixture evaluates
   identically.

## Negative cases

- fold edge not on the piece boundary: controlled validation error;
- internal paths referencing unknown or non-piece entities: controlled error;
- reverse flag on inline spans rejected (meaningless);
- notch geometry values non-finite or negative: rejected;
- print packing must not overlap piece labels across packed pieces.

## Acceptance

1. All five features implemented with golden print evidence.
2. Zero changes required to existing canonical patterns; identical output
   for them proven.
3. Schema doc updated; bindings fresh; validation server-side.
4. Full verification matrix, coverage floor, audits, proof of completion.

## Conformance

Conforms to the versioning policy additive-minor class. No breaking
change, no migration, no UI-state artifacts.
