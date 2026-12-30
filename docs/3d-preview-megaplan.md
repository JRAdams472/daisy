# Megaplan: 3D preview and cloth draping

> Status: revised direction approved by the user on 2026-12-26. The phase
> contracts are tracked as GitHub issues before implementation.
> Progress: N7 - Geometric preview kernel merged (PR #30). N8 - Cloth mesh
> and stitch topology merged (PR #35). N9 - Accurate drape kernel merged
> (PR #36). N10 - Dual-mode client viewer merged (PR #37). N11 coverage
> extensions and N12 cloth quality (#32/#33) remain.

## 1. Direction

The 3D garment view is a core product capability. It has two modes with
different correctness and latency goals:

- **Fast geometric preview.** A deterministic geometric assembly gives an
  immediate visual preview while measurements or pattern inputs change. It is
  approximate fit visualization, not physical fit truth. The budget is 500 ms
  per canonical garment in wasm32, including serialization.
- **Accurate cloth drape.** A physically constrained cloth model drapes the
  actual flat pattern pieces over a solid measurement-driven dress form. This
  mode is asynchronous. Seconds are acceptable for an interactive accurate
  preview, and minutes are acceptable for a final high-quality render.

Cloth draping is a primary objective of the application. The geometric mode
exists because it is useful immediately and because the accurate mode needs a
deterministic initial placement. It does not replace the cloth pipeline.

## 2. Conformance to governing documents

- `docs/specification.md` section 3, commitment 1 (one kernel, two targets):
  the correctness-reference cloth implementation lives in portable Rust and
  compiles to native and wasm32. Rendering lives in the web client. Optional
  acceleration may exist later, but it cannot be the only correctness path.
- Commitment 2 (schema single source of truth): this plan assumes no schema
  amendment. Assembly uses the semantic roles, `dartIntakes`, and `dartFolds`
  already present in canonical definitions. If those data cannot determine
  stitching unambiguously, implementation stops for an explicit schema
  convention decision.
- `docs/pattern-schema-v0.md`: patterns remain data. Preview and drape
  computation are pure functions of evaluated pattern output, measurement
  input, solver settings, and fabric settings.
- ADR 0003: op-generated pieces are ordinary schema pieces after expansion.
  Coverage for non-canonical pieces remains phased rather than assumed.
- Measurements and project content are sensitive. Evidence uses synthetic
  profiles only.

## 3. Architecture sketch

```
pattern-kernel/
  form.rs        measurement-driven solid dress form and collision queries
  assemble.rs    role-inferred pieces, seams, dart pairs, stitch topology
  mesh3d.rs      boundary-conforming flat cloth meshes and rest geometry
  wrap.rs        fast geometric wrapping and accurate-mode initial placement
  drape.rs       asynchronous cloth solve, equilibrium detection, diagnostics
  api.rs         portable work boundary and bounded serialized artifacts
clients/web/
  preview3d/     dual-mode viewer, fast preview interaction, accurate-job
                 progress/cancellation/cache controls
```

The accurate pipeline is:

1. Evaluate the expanded pattern in canonical millimetres.
2. Build a measurement-driven solid dress form. The form is a collision
   volume, not a target surface onto which fabric is projected.
3. Triangulate each flat pattern piece with boundary-conforming mesh vertices
   on seams, dart legs, folds, necklines, armscyes, hems, and waistlines. Rest
   lengths come from the flat pattern. Darts are openings in the rest mesh;
   they are not subtracted from a width model.
4. Infer assembly topology from roles. Side and shoulder seams become stitch
   constraints. Dart intake legs become stitch constraints. Fold metadata
   influences bending behavior where sufficient information exists.
5. Use the geometric wrapping stage to place panels around the form. This is
   only the initial configuration. It must be close enough that stitching and
   collision handling can recover a plausible dressed state.
6. Stitch with reduced or zero gravity and temporary attachments where needed.
   Then enable gravity and solve cloth motion against the solid form with
   thickness and friction. Self-collision is introduced as a quality milestone
   because of its cost.
   Canonical schema-v0 garments carry no closure data (zippers, buttons), and
   mirror-paired pieces leave centre front/back edges physically open. An open
   waistline hoop cannot stay on the form no matter how well the solver
   converges, so the N9 solver adds documented mirror-centre closure
   constraints between mirror-image centre-edge vertices as the dressing-time
   analogue of a zipper or button closure. This is a dressing assumption of
   the solver, not a schema or pattern mutation; the mode is configurable,
   echoed in diagnostics, and participates in cache identity. Real closure
   modeling belongs to future pattern/schema work, not the solver.
7. Stop at a declared equilibrium or step/time limit. Emit the final mesh,
   collision/strain/equilibrium diagnostics, solver settings, and a cache key.

`rapier-cloth-core` is the initial solver candidate for the accurate-mode
spike because it is MIT-licensed, portable to wasm32, supports f64, and has
mesh stitches, XPBD constraints, bending, targets, and collision interfaces.
It is young, so N8/N9 must validate it before treating it as a permanent
dependency. If it fails those contracts, the fallback is a small kernel-owned
XPBD implementation guided by the same published techniques.

GarmentCode and NVIDIA Warp remain research references. The GarmentCode Warp
fork is restricted to non-commercial research/evaluation use, and the stack is
Python/CUDA rather than portable Rust/wasm. Current upstream Warp is Apache
2.0, but using it in production would still require a Python or native GPU
runtime outside Daisy's kernel architecture.

## 4. What S1 established

The S1 prototype proved several useful things:

- role-inferred side seams can coincide exactly under the shared width model;
- wasm32 cost for the geometric prototype was comfortably below even the old
  50 ms target;
- the output visually reads as a bodice or skirt well enough for a fast
  preview after seam-constrained correction;
- shoulder geometry does not follow from horizontal cross-section projection;
- removing dart width only in the crosswise coordinate leaves a large shoulder
  residual;
- rotating the shoulder dart in the flat plane does not repair the dominant
  front/back depth error, and aggressive rotation tears the side seam.

The conclusion is architectural. A horizontal projection can seed the cloth
placement and power the fast mode. It cannot be the accurate garment model.
The accurate model has to preserve flat fabric rest geometry, stitch seams and
darts, and resolve shape against a solid form.

## 5. Phases

### N7 - Geometric preview kernel

Productionize the fast geometric mode for canonical bodice and skirt:
measurement-driven form, role-inferred assembly, deterministic wrapping,
mirrored piece meshes, topology/diagnostic artifacts, validation, fixtures,
native/wasm parity, and performance evidence. The 500 ms budget applies here.
The seam-constrained shoulder correction must be documented as part of the
approximation and must report its displacement. This phase produces a useful
preview and the placement seed needed by cloth work.

### N8 - Cloth mesh and stitch topology

Build the cloth-ready representation independent of dynamic simulation:
boundary-conforming flat piece meshes, controlled mesh density, dart openings,
seam/dart stitch correspondence, handling for unequal seam lengths and ease,
solid-form collision queries, golden topology fixtures, and negative-case
validation. Evaluate `spade` for constrained triangulation and validate the
`rapier-cloth-core` mesh contract against Daisy geometry.

### N9 - Accurate drape kernel

Integrate the accurate CPU solver in native Rust and wasm32. Implement initial
placement, stitching, temporary attachments, gravity activation, solid-form
collision, equilibrium detection, strain/collision diagnostics, deterministic
solver settings, cancellation-friendly stepping, and synthetic evidence for
canonical skirt and bodice. This phase is asynchronous by design. Minutes are
acceptable for final-quality output; the exact acceptance budget is set from
measured evidence rather than the fast-preview budget.

### N10 - Dual-mode client viewer

Add the browser viewer: fast geometric preview during editing, accurate drape
as an explicit asynchronous action, progress/cancellation, cache reuse, mesh
rendering, form visibility controls, piece coloring, and clear labeling that
fast mode is approximate. Bundle cost and lazy loading are planned against the
existing client bundle follow-up.

### N11 - Coverage extensions

Extend garment coverage after the canonical bodice/skirt path is stable:
op-generated pieces, sleeves, collars, dress assembly, and then trousers as a
separate feasibility decision.

### N12 - Cloth quality and acceleration

Improve physical quality and throughput after correctness is established:
self-collision, fabric presets, resolution scaling, solver tuning, optional
WebGPU acceleration, and high-quality final-render settings. Any accelerated
path must agree with the portable CPU reference within documented tolerance.

## 6. Open risks

- **Initial placement.** Cloth collision handling can prevent new penetration
  more easily than it can untangle a badly interpenetrated initial state. The
  geometric seed and temporary attachments need their own evidence.
- **Meshing quality.** Seam and dart stitches require boundary-conforming
  vertices. A loose grid inside a polygon is not enough.
- **Unequal seam lengths.** Real patterns use ease. Stitch correspondence must
  distribute length differences deterministically instead of assuming equal
  sample counts imply equal material length.
- **Solver maturity.** `rapier-cloth-core` is promising but young. N8 includes
  a dependency validation gate rather than assuming permanent adoption.
- **Self-collision cost.** Measured wasm cost rises by roughly an order of
  magnitude in the simple benchmark when self-collision is enabled. (#33
  update: the feared order-of-magnitude cost did not materialize in the
  garment pipeline — measured 1.27-1.6x at production mesh densities, rising
  to ~5x at the finest density where collision candidate work scales
  superlinearly; see `docs/evidence/33-cloth-solver-scale/`.)
- **Accuracy claims.** A draped mesh is still a model. Material calibration,
  body-shape accuracy, seam allowance behavior, and fit interpretation need
  careful user-facing language.

## 7. Explicit non-goals

- No Python, CUDA-only, or NVIDIA-only production runtime requirement.
- No remote GPU service in the initial architecture.
- No editing garment geometry in 3D.
- No claim that fast geometric mode is physical fit truth.
- No schema amendment without an explicit user-approved convention decision.
- No server persistence of drape results in N7 through N10 unless a later
  issue approves it.
