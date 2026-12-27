# Daisy system specification

> Status: draft for review. The specification for the multi-user rebuild.
> Rationale in `retrospective.md`; the data format in `pattern-schema-v0.md`.

## 1. Vision

A multi-user pattern-drafting service:

- A **canonical library** of base patterns (blocks and design operations,
  seeded from the verified construction set in v1).
- Users **use** canonical patterns with their own measurements, **modify**
  them for personal use (deltas or private copies), and **author** new
  patterns or pattern pieces visually on the drafting board.
- Users **submit** patterns for sharing; **admins approve** through a
  review queue (lena2's recipe workflow, mapped one-to-one).
- Patterns are **data** (`pattern-schema-v0`), never code. Anything the
  server stores must be evaluable by the platform's interpreter alone.

## 2. Lifecycle model (from lena2's recipes)

```
                 submit                approve
private ──────────────────▶ pending ──────────────▶ approved (canonical)
  ▲                           │                          ▲
  │         rescind           │ reject (with reason)     │ edit proposals
  └───────────────────────────┴──────────────────────────┘
```

- **Ownership**: user-owned rows are private by default; canonical rows are
  platform-owned. Visibility queries scope to `canonical + mine`.
- **Approve in place** — the row keeps its identity so references (user
  projects, deltas) survive the transition, exactly as lena2's approval.
- **Reject** returns the pattern to the author with a reason; **rescind**
  pulls a pending submission back.
- **Deltas**: personal modifications to a canonical pattern are overlays
  with staleness detection when the canonical pattern is edited (lena2's
  `RecipeDelta` semantics; v1's alteration-delta model).
- **Edit proposals**: a user upstreams a concrete improvement to a canonical
  pattern; admin approval applies the payload verbatim.
- Admin queue: oldest submissions first, approve/reject with reason.

Differences from lena2 worth noting: no households (single-user ownership
suffices at first — revisit if shared drafting appears); patterns are
*executable definitions*, so submission validation includes schema
validation + evaluability on canonical fixtures before a human ever looks.

## 3. Architecture

```
rust/
  crates/
    pattern-schema/   — serde types for pattern-schema-v0; ts-rs export of
                        TypeScript types; single source of truth
    pattern-kernel/   — expression evaluator, geometry (vec/bezier/graph),
                        pieces, seam allowances, print layout.
                        Compiles to native (server) AND wasm32 (client).
    server/           — axum + sqlx + Postgres: auth, pattern CRUD +
                        lifecycle, approval queue, validation on submission,
                        project/document persistence, sharing.
clients/
  web/                — React/TS drafting board (ported from v1 src/ui +
                        src/board interaction layers), consuming the kernel
                        through wasm-bindgen. Print/PDF via kernel.
data/
  migrations/         — sqlx migrations: users, patterns, versions, deltas,
                        proposals, projects.
```

Key architectural commitments:

1. **One kernel, two targets.** The geometry/evaluation engine compiles to
   WASM for the browser and native for server-side validation. This is the
   reason for Rust — not the backend itself, which is ordinary lifecycle
   plumbing.
2. **Schema types in Rust with `ts-rs`** — backend validation, WASM kernel,
   and TS client all consume the same definitions. No drift.
3. **The server is structurally simple**: auth + CRUD + status machine +
   validation hooks. Complexity lives in the kernel and the client.
4. **The client keeps v1's interaction model**: canvas board, parametric
   authoring, alteration deltas — the UI layer is ported, not redesigned.

## 4. Migration validation (the correctness contract)

The v1 codebase is the executable spec:

1. **Golden fixtures**: record v1's evaluated geometry for canonical
   profiles (size-12 and one large size) for every block and op — point
   positions, arc lengths, piece outlines. JSON snapshots, generated once
   from the TS implementation.
2. **Kernel port acceptance**: the Rust evaluator reproduces every golden
   position within 0.01mm.
3. **Definition transcription acceptance**: each verified v1 construction
   expressed in schema-v0 reproduces its fixture set.
4. The golden fixtures are the authoritative verification artifact; no
   separate re-verification is required.

## 5. Phase plan

| Phase | Scope | Acceptance |
|---|---|---|
| N0 — Foundation | New repo, CI, Rust workspace skeleton, schema crate types compiling, ts-rs export | `cargo test` green; TS types generated |
| N1 — Kernel port | evaluator + geometry + pieces in Rust; golden-fixture harness | all golden positions match |
| N2 — Definitions | transcribe skirt + bodice + trouser into schema-v0 JSON; evaluator-from-schema | fixture reproduction; no TS involved |
| N3 — Backend | Postgres, auth, pattern CRUD, lifecycle state machine, validation on submit, admin queue | integration tests over the lifecycle incl. reject/rescind/proposal paths |
| N4 — Web client | board UI port, WASM kernel wiring, measurement profiles, piece rendering, print/PDF | parity with v1 interaction; PDF output matches v1 |
| N5 — Sharing workflows | submit/approve UI, deltas on canonical, edit proposals, public library browsing | end-to-end: author → submit → admin approve → second user uses + modifies |
| N6 — Ops library port | the nine v1 ops as platform features over schema entities, roles-targeted | op fixture reproduction; ops compose |
| N7 — Geometric preview kernel | fast approximate 3D preview for canonical bodice/skirt; assembly topology and diagnostics in kernel | wasm32 under 500 ms per garment; synthetic mesh/seam evidence |
| N8 — Cloth mesh and stitch topology | boundary-conforming flat cloth meshes, dart/seam stitch correspondence, solid-form collision queries | deterministic golden topology fixtures; native+wasm parity |
| N9 — Accurate drape kernel | asynchronous CPU cloth draping over the solid dress form | canonical skirt/bodice reach documented equilibrium and quality gates |
| N10 — Dual-mode 3D client | browser viewer for fast preview plus explicit accurate-drape jobs, progress, cancellation, and cache behavior | browser evidence for both modes |
| Later | grading/size charts, garment coverage extensions, cloth quality/acceleration, collaboration |

Ops come *after* sharing deliberately: the base library can ship without
them; they are the first platform-feature release exercising the
ops-are-invoked-not-defined decision.

## 6. Non-goals for the initial build

- No collaborative real-time editing.
- No 3D preview (architected for, not built).
- No households/teams.
- No pattern versioning beyond the lifecycle states (versioning is a
  follow-up once sharing is live — canonical edit history matters then).
- No import of v1 user projects (v1 was single-user; nothing to migrate).

## 7. Open risks

- **WASM/kernel boundary ergonomics** — how much board interaction crosses
  the wasm-bindgen boundary per frame. Mitigation: evaluate in bulk (doc
  in → positions out), keep interaction math (hit testing, snapping) in TS.
- **Expression surface syntax for point references** (schema §7) — resolved
  in N1.
- **Auth choice** — lena2's provider model is the reference; decide early
  in N3 whether to reuse its shape.
- **`len()` evaluation order** — geometry-dependent expressions make the
  evaluation graph two-phase in practice (positions → lengths → positions).
  Cycle detection must treat `len()` edges correctly; this is the one
  genuinely novel evaluator problem. Prototype it first in N1.
