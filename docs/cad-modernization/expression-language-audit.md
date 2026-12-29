# Expression-language capability audit

> Workstream 4 of the CAD modernization discovery (#31). Status: **decisions
> recorded** — no expression expansion occurs here; any accepted addition
> requires user approval and a dedicated implementation contract.
>
> **Post-migration update (#45, 2026-04-25):** the re-expression migration
> this audit recommended is implemented. Post-migration usage measurements:
> `point()` references **93** across bodice+trouser (was 0), `len()` uses **2**
> (the back/front dart-fold lengths, was 0), derived positional helper
> parameters **eliminated: 46** (bodice derived params 45 -> 23, trouser
> 35 -> 11). Evaluated geometry is bitwise identical on every canonical
> fixture on native and wasm targets; the usage table below remains the
> pre-migration measurement for historical reference.

## Method

Audited the candidate capabilities named in the discovery issue against
the actual expression corpus: **386 expressions** across the three
canonical patterns (skirt, bodice, trouser). Measured usage:

| feature | uses in canonical corpus |
| --- | --- |
| arithmetic `+ − × ÷`, parentheses, unary minus | ubiquitous |
| `round(x, unitStep)` | 28 |
| `select` + comparisons | 10 (all size banding) |
| `sqrt` | 7 (circle–line intersection algebra) |
| `max` | 1 |
| `min`, `abs` | 0 |
| `point("…").x/.y` references | **0** |
| `len("edge", …)` | **0** |

The two zeros are the audit's most important measurement. The schema's
flagship ergonomic features — point references and lazy geometric
measurement — are **unused** in the canonical corpus. Instead the bodice
transcription manually re-derives coordinates into **45 derived positional
helper parameters** (`x9`, `y12`, `backShoulderLen`, `frontFoldDx`, …) —
precisely the verbose inlining the retrospective identified as the
authoring pain that `point()` and `len()` exist to eliminate. Conclusion
before any candidate evaluation: **the language is already underused
relative to its power; the burden of proof for new capabilities is high.**

## Candidate decisions

### Trig functions (`sin`/`cos`/`tan`/`atan2`) — DEFER

Canonical drafting uses `sqrt`-based circle–line intersection algebra
throughout (shoulder tips, collar geometry) — the drafting tradition is
intersection-based, not angle-based, and the corpus proves it needs no
trig. Prior-art CAD systems lean on angle-driven constructors because
their construction graphs are lower-level. A concrete Daisy requirement
would be an authoring need like "distribute fullness evenly by angle"
that cannot be expressed as intersection algebra — none exists in the
canonical garments or approved ops. Revisit if a concrete op or pattern
demonstrates it. The proof obligation on acceptance: parser/dependency
tests, negative cases (domain errors), totality analysis, canonical
fixture impact, generated bindings, user approval.

### Exponentiation (`pow` or `^`) — REJECT for now

No drafting formula in the corpus uses non-integer or large exponents;
`square`/`cube` cases are written as multiplication. `sqrt` covers the
only radical the drafting tradition uses. Adding `pow` invites misuse
(precision blowups for large exponents) for zero demonstrated need.
Reconsider only with a concrete formula in hand.

### Ternary sugar (`cond ? a : b`) — REJECT

`select(cond, a, b)` already expresses it exactly. Sugar duplicates an
existing total form, doubles the parser surface, and buys nothing but
familiarity. The readability problem in banding is nested-select
**depth**, not keyword shape — and that is addressed by the grading
decision (size chart), not by syntax.

### Boolean operators (`and`/`or`/`not`) — DEFER, weakly

No canonical expression combines conditions today. Products of
comparisons already encode conjunction (`(a>0)*(b>0)`) awkwardly. If
multi-condition banding arrives with real size charts, boolean operators
become genuinely useful — but that moment has not arrived, and the
grading decision deliberately routes multi-axis sizing through table data
rather than compound expressions. Defer to the first concrete compound
condition.

### Geometric length/angle references beyond `len()` — partly REJECT, partly already-present

- Angle measurement (`angle(p1, p2, p3)` or edge-angle functions):
  **reject** — no canonical construction measures angles; drafting is
  length/length and length/angle-of-intersection based, and angles of
  constructed geometry are derived outcomes, not inputs.
- Additional length forms (straight-line distance `dist(p1,p2)`):
  **defer** — currently expressible as `len()` on a named segment or via
  point references and sqrt. A convenience form is plausible but unmotivated;
  the corpus has not needed it because it inlines instead (see below).

### Multi-band table sugar (`band(x, …)`) — REJECT as expression syntax; the need is real but belongs to data

The grading decision document addresses this directly: band tables are
data (registry size chart), not expression syntax. Nested-select depth is
the symptom; the fix is table lookup, not deeper expression machinery.

## The actual finding: use what exists before adding anything

The audit's actionable output is not an addition but a **migration
opportunity**: re-expressing the bodice/trouser positional helper
parameters through `point()` references and `len()` would

- collapse much of the 45-parameter derived-parameter surface into
  readable construction expressions,
- eliminate an entire class of transcription errors (the helper layer is
  manual algebra duplicated per point),
- exercise the lazy dependency-tracking paths — including `len()` cycle
  detection — that today have no canonical coverage at all,
- produce the honest evidence of whether the existing forms are actually
  sufficient in practice, which is the only sound basis for judging
  future additions.

This becomes a child-issue candidate: *canonical pattern re-expression
using point references and len(), with golden-fixture equality as the
correctness proof*. It changes no semantics — evaluated geometry must be
identical — so it is safe, bounded, and high-value.

## Safety invariants confirmed

Nothing in this audit weakens the locked properties: no eval, no loops,
no user-defined functions, no unbounded recursion, finite evaluation,
dependency tracking, server-side evaluability. Every defer/reject
decision above preserves the current total language unchanged; the one
accept-flavored outcome (re-expression) uses only forms that already
exist and are already total.
