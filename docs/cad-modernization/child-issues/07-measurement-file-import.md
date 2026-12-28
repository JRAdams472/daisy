# Draft child issue: measurement-file import with privacy stripping

> Drafted by discovery #31 · CONDITIONAL — only proceed if the user wants
> measurement interoperability at all · depends on measurement registry v1

## Scope

Bounded import of externally produced measurement files onto registry
keys, per the interoperability decision (`docs/cad-modernization/schema-versioning-and-interop.md` §2):

- independent implementation from format facts only — no copied code,
  fixtures, schema text, or corpus material; licensing review confirmed
  in the PR;
- strip all non-measurement personal metadata (names, birth dates, sex,
  contact details, notes, free-form labels) at the boundary — never
  stored, never logged, stripping is not optional;
- map measurement values through the registry versioned alias table;
- explicit unit conversion at the boundary; mixed or unknown units fail
  closed;
- deterministic unsupported-measurement reporting: every unmappable key
  listed in a controlled report, never silently dropped;
- imported values validated against registry plausible ranges (warnings)
  and positivity (errors).

## Implementation steps

1. Format research summary in-repo: facts only, no copied material.
2. Parser with resource bounds (file size, entry count, depth).
3. Privacy stripping layer with test evidence that stripped fields never
   reach the profile model.
4. Alias mapping + unit conversion + validation pipeline.
5. Import UI with honest labeling ("import measurements", unsupported-key
   report surface).

## Negative cases

- malformed XML/JSON, oversized files, deep nesting: controlled errors;
- unknown units or mixed-unit ambiguity: fail closed;
- unsupported measurement keys: reported, not dropped;
- personal metadata fields: stripped in every tested variant;
- negative/zero/non-finite imported values rejected.

## Acceptance

1. End-to-end import evidence with synthetic fixture files.
2. Privacy-stripping proven by negative tests on every metadata field class.
3. No external code or corpus material in the repo; licensing review comment.
4. Full verification matrix, coverage, hardening review (parsing +
   privacy are security-sensitive), proof of completion.

## Conformance

Conforms to the interoperability decision: measurement import only,
honest labeling, fail-closed determinism, canonical millimetres at the
boundary.
