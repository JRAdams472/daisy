# 0003 - Ops as kernel-side data-only expansion

Date: 2027-02-06

## Status

Accepted for N6. Implements the schema-v0 decision that ops are invoked,
not defined (pattern-schema-v0.md, design decision 5).

## Context

Schema v0 states that a definition may apply platform ops by kind + params
and that op implementations are platform releases. N6 is the first release
exercising that decision, so the concrete execution model had to be fixed:

- where in the pipeline ops run;
- what form their output takes;
- how op output relates to the stored definition;
- how ops compose when several are applied in sequence;
- what limits keep op expansion inside the platform's data-not-code and
  resource bounds.

Two broad options existed: evaluating ops as geometry-producing code at
render time, or expanding ops into schema entities before evaluation. The
first would reintroduce a code execution path the schema explicitly rules
out and would make stored patterns depend on runtime behavior the
interpreter cannot reproduce.

## Decision

- Ops run inside `pattern-kernel` as a pure **expansion pass** that runs
  before evaluation. `evaluate_pattern` expands `definition.ops` and then
  evaluates the expanded definition through the same total evaluator used
  for hand-authored definitions.
- Expansion output is **data only**: new points, segments, curves, and
  pieces expressed in schema form. Op geometry is written as inline source
  expressions referencing measurement parameters where the v1 precedent is
  parametric, and as baked literal coordinates where v1 baked literals
  (curve-edge split interpolation in `boxPleat`).
- Ops are **roles-targeted**. They locate points and edges by semantic
  roles (`centre-back`, `centre-front`, `hem`, `waistline`, `armscye`,
  `neckline`) rather than by entity name, so they apply across definitions
  that follow the role conventions.
- Ops compose **in array order**. Each op consumes the definition produced
  by the previous ops, so ordering is significant and deterministic. An op
  that cannot find its required role targets in the input definition is a
  no-op rather than an error; the stored definition still validates.
- Op output entities live on dedicated layers named `layer-op-{n}-{kind}`
  and carry the op kind as a role, so downstream tooling can attribute
  generated geometry to the op that produced it. Entity names are
  unique-per-definition via the op builder.
- Pieces redeclared by an op replace the original piece boundary
  wholesale; the original piece entity is not mutated in place. The
  expanded definition is an evaluation artifact only — the stored
  definition is never rewritten by expansion.
- Measurement-sensitive ops (sleeve, collars, ruffle, slit, boxPleat)
  internally evaluate the current expanded base to measure or sample
  geometry — tape-on-edge curve lengths, slash intersections, hem
  positions. Those measurements are baked into generated entity
  expressions as literals or parametric expressions. This is not v1's
  stale bake-and-reapply pipeline: expansion re-runs in full on every
  evaluation, so measurement overrides always propagate through the whole
  op sequence in one pass. No expanded pattern is ever persisted or
  treated as authored data.
- Post-evaluation point deltas (manual alterations) are not inputs to op
  expansion. Expansion clears `point_deltas` from its internal measurement
  passes, so ops always compose over the parametric base; deltas remain
  post-evaluation overlays applied after the expanded definition is
  evaluated. A manual alteration therefore never silently changes what an
  op measures.
- Expansion is bounded: at most 32 ops per definition, per-kind parameter
  allowlists, string/number/array magnitude limits, and caps on expanded
  points, edges, and pieces. Unknown op kinds and out-of-shape parameters
  are validation errors, not silent ignores.
- Slit hem detection uses centre/hem point roles plus boundary adjacency
  rather than a unique whole hem edge, and `boxPleat` split points inherit
  their source edge roles. This keeps `slit` applicable after `boxPleat`
  has fragmented the hem edge into parts, so both composition orders are
  deterministic.

## Consequences

- Stored patterns remain evaluable by the platform interpreter alone; no
  op-specific execution path exists at render time.
- Any consumer of the kernel (server validation, browser WASM, future
  native tools) expands ops identically because expansion is kernel-side.
- Definition authors must follow the role conventions for ops to apply;
  the op-library reference documents required roles per op.
- Ops that depend on a contiguous hem edge (for example `ruffle`) may not
  apply after `boxPleat` fragments that edge; ordering guidance is
  documented in the op-library reference.
- Because expansion bakes some literals, changing measurements re-runs the
  full expansion + evaluation pipeline; there is no incremental path. This
  matches v1 behavior.
