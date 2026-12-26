# Megaplan: 3D preview

> Status: draft for user approval. When approved, `docs/specification.md`
> section 5 gains the phases defined here and the "Later" line drops
> 3D preview.

## 1. Direction (user-approved 2026-12-26)

- **Fidelity: geometric assembly, not cloth simulation.** Pieces are
  wrapped onto a measurement-driven dress form through deterministic
  kernel geometry. The preview shows fit silhouette and garment shape,
  not fabric behavior. Cloth simulation is deliberately left out of this
  megaplan, but it is an expected later add-on rather than an alternative
  to it: draping pipelines need a collision body (the dress form), an
  initial configuration (the wrapping), and seam constraints (the
  assembly topology) — exactly what this plan builds. Physics readiness
  is therefore a design requirement of the assembly stage (section 3),
  not a phase of its own.
- **Coverage: canonical bodice and skirt garments.** Trousers (crotch
  inseam assembly is the hardest case) and arbitrary user-authored pieces
  are explicitly later.
- **Structure: research spike first.** The assembly geometry is the
  riskiest unknown; a timeboxed prototype proves it before the phase
  issues are committed to.

## 2. Conformance to governing documents

- `docs/specification.md` section 3, commitment 1 (one kernel, two
  targets): all preview geometry — dress form, assembly inference,
  wrapping — lives in `pattern-kernel` and compiles to native and
  wasm32. Rendering lives in the web client; no DOM or GPU dependency
  enters the kernel.
- Commitment 2 (schema single source of truth): this plan requires **no
  schema change**. Assembly is inferred from the semantic roles the
  canonical definitions already carry (`side-seam`, `centre-back`,
  `centre-front`, `shoulder`, `armscye`, `neckline`, `hem`, `waistline`).
  If the spike proves inference insufficient, that is a schema amendment
  decision requiring explicit user approval, not a silent addition.
- Commitment 3/4: the server is untouched; the client keeps its
  interaction model. The preview is a read-only visualization surface.
- `docs/pattern-schema-v0.md`: patterns remain data; preview computation
  is a pure function of evaluated pattern output.
- ADR 0003: op-generated pieces are ordinary schema pieces after
  expansion, so ops output previews with no special casing.

## 3. Architecture sketch

```
pattern-kernel/
  form.rs        — parametric dress form: cross-sections lofted from
                   measurement profile (neck/shoulder/bust/waist/hip),
                   symmetric, millimetres, deterministic
  assemble.rs    — seam-mating inference from roles; per-piece region
                   assignment; garment-width model per vertical level.
                   Emits a first-class GarmentTopology artifact: mated
                   seam-edge pairs with vertex-level correspondence and
                   per-piece surface parameterization metadata. The
                   geometric viewer only renders positions, but the
                   topology is what a future cloth solver consumes as
                   constraints — emitting it now is nearly free because
                   the correspondence exists by construction, while
                   reconstructing it later from proximity would be a
                   fragile redo
  wrap.rs        — piece wrapping: for each piece point, map vertical
                   level to a form cross-section and horizontal garment
                   position to arc position on that section, offset by
                   the piece's ease at that level. Pieces are
                   retessellatable surfaces: interior subdivision density
                   is a parameter, not a boundary-only bake, so a future
                   solver can raise mesh resolution without rework.
                   Emits triangulated meshes + seam-coincidence
                   diagnostics
clients/web/
  preview3d/     — three.js viewer panel consuming kernel meshes through
                   the existing WASM work boundary (orbit camera, piece
                   coloring, form translucency)
```

Key insight the spike must validate: because canonical blocks are drafted
to the same measurements the form is generated from, projecting both
mates of a sewn seam through the same garment-width model makes their 3D
positions coincide by construction. If seam coincidence holds within a
small tolerance in practice, assembly needs no iterative solver at all.

## 4. S1 — Research spike (timeboxed, one prototype PR, not merged)

**Question:** does role-inferred assembly with projection wrapping produce
a plausible, non-degenerate garment preview for the canonical bodice and
skirt at size 12 and the sizeIndex-24 large profile?

**Build:**

1. `form.rs` prototype: lofted cross-section form from the bodice/skirt
   measurement profile. Cross-sections as superellipse-ish closed curves
   parameterized by width/depth per level; vertical interpolation between
   level heights.
2. `assemble.rs` prototype: for the bodice definition — Back/Front side
   seam mating, shoulder mating, centre lines on the form's sagittal
   plane; for the skirt definition — the same minus shoulder/armscye.
3. `wrap.rs` prototype: projection wrapping as above, including dart
   intake absorption (dart width is removed from the garment-width model
   at dart levels, so darts read as shape rather than bulk).
4. Mesh emission as JSON plus OBJ for offline inspection, including the
   GarmentTopology artifact (mated edge pairs, vertex correspondence,
   piece parameterization) even though nothing consumes it yet.
5. Offline rendering evidence: static three.js or matplotlib renders
   committed to the spike PR as screenshots — front/side/back views of
   bodice and skirt at both measurement profiles.
6. Seam-coincidence report: max/mean distance between mated seam edges
   in 3D, per garment, per profile. No solver, no iteration.

**Success criteria:**

- mated side/shoulder seam edges coincide within 5 mm mean / 15 mm max;
- no mesh self-intersection gross enough to be visible in the evidence;
- the garment visually reads as a bodice/skirt on a form to the user
  (the user reviews the screenshots — this is ultimately their call);
- all computation completes in under 50 ms per garment in wasm32.

**Failure handling:** if coincidence fails, the spike report identifies
whether the fix is metadata (schema amendment decision), better wrapping,
or a small constraint relaxation pass — and the phase plan is revised or
the feature descoped before any phase issues are filed.

**Timebox:** one PR. If it cannot reach a go/no-go in that scope, the
report says what was learned and stops.

## 5. Post-spike phases (sketch — refined by spike results)

- **N7 — Preview kernel.** Productionize form/assembly/wrapping with
  golden mesh fixtures (vertex positions at both profiles), wasm32
  parity, coverage, validation of degenerate inputs (missing roles,
  non-canonical pieces → controlled empty preview, never a panic).
  The first implementation slice must use dart-aware closure geometry:
  the S1 spike showed that removing intake only in the crosswise
  coordinate leaves a 66 to 112 mm shoulder residual. N7 therefore needs
  a closure model driven by the existing `dartIntakes` and `dartFolds`
  metadata that transforms vertical as well as crosswise coordinates.
  A deterministic seam-alignment pass may remain for diagnostics or a
  small bounded final correction, but it must report displacement and
  must not hide large underlying mismatches. No schema amendment is
  currently assumed; if closure cannot be made deterministic from the
  existing metadata, that becomes an explicit schema-convention decision
  before implementation continues.
- **N8 — Client viewer.** three.js preview panel in the web client:
  camera controls, piece/role coloring, form toggle, measurement-profile
  rewrap. Bundle impact planned against issue #16 (three.js is large;
  the viewer must lazy-load). Browser evidence per the wiki-screenshots
  discipline.
- **N9 — Coverage extensions.** Ops-generated pieces in preview (sleeve
  set-in, collars as wrapped bands), dress assembly (bodice+skirt waist
  mating), then trousers feasibility assessment as its own decision.
- **N10 (uncommitted) — Cloth simulation feasibility.** Only after N7–N9
  ship and only by explicit user decision: XPBD-style relaxation over the
  GarmentTopology seam constraints with the dress form as collision body,
  initial state from the wrapping stage. This entry records intent, not
  commitment; it is scoped by its own megaplan if it ever activates.

Each phase ends with the hardening gate; new attack surface is minimal
(read-only client visualization) but numeric-stability and
resource-bound review applies to the kernel mesh pipeline.

## 6. Open risks

- **Ease distribution.** Blocks carry wearing ease; wrapping must place
  fabric outside the form by the right margin per level or the garment
  clips into the form. The spike's visual evidence is the real test.
- **Armscye/sleeve.** Sleeve cap assembly is the least determined by
  roles; N9 treats it as its own problem. Bodice preview must not depend
  on it.
- **Skirt waist-to-hip shaping** is dart-driven; dart absorption quality
  dominates skirt realism.
- **three.js bundle size** interacts with open issue #16; N8 plans the
  split rather than absorbing the cost silently.

## 7. Explicit non-goals for the whole megaplan

- No cloth simulation, physics, or fabric properties in N7–N9 (assembly
  must merely stay physics-ready per section 3; the solver itself is the
  uncommitted N10).
- No user-authored-piece generality beyond the canonical garment types.
- No editing in 3D — the preview is read-only.
- No server involvement, no persistence, no new schema version.
