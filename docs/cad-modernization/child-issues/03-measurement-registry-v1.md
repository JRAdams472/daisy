# Draft child issue: measurement registry v1

> Drafted by discovery #31 · not approved work until the user creates it as a real issue

## Scope

Implement the measurement registry as specified in
`docs/cad-modernization/measurement-registry-and-grading.md`:
a versioned JSON data document (`data/measurement-registry-v1.json`)
covering exactly the 18 keys the canonical patterns use, embedded in the
kernel, consumed by the client through the wasm boundary.

- registry entries: key, human name, measuring instruction, body region,
  dimension kind, synthetic default, plausible range, versioned aliases;
- classification cleanup: `standHeight` moves to construction; garment
  preferences (`skirtLength`, `dart`) flagged as non-body data;
- reconciled synthetic defaults ending the per-garment divergence
  (hip 960/920/940 becomes one reference value);
- kernel validation API: key existence, dimension kind, plausible-range
  warnings consumed by profile validation client- and server-side;
- client UI consumes human names/instructions/regions instead of raw keys.

## Implementation steps

1. Author the registry JSON with synthetic values only.
2. Embed in kernel (include_str or build step); expose validation through
   the existing wasm work boundary.
3. Client profile creation/validation consumes registry metadata.
4. Reconcile canonical pattern defaults against the registry or document
   deliberate divergences.
5. Tests: registry integrity (keys unique, ranges sane, aliases
   non-conflicting), validation behavior, client rendering of metadata.

## Negative cases

- unknown keys in profiles: warning, never silent acceptance as body data;
- plausible-range violations warn but never hard-fail (bodies vary);
- non-positive/non-finite values remain hard errors;
- registry/schema drift: a canonical pattern referencing an unregistered
  key fails validation loudly in tests.

## Acceptance

1. Registry covers exactly the canonical keys; every canonical body
   parameter resolves to a registry entry.
2. Client measurement UI shows human names and instructions.
3. Profile validation uses registry ranges client- and server-side.
4. No schema change; bindings unchanged except new registry types.
5. Full verification matrix, coverage floor, proof of completion.

## Conformance

Conforms to the registry decision document: data not schema, no second
source of truth, canonical millimetres, synthetic fixtures only.
