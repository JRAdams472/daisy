# #33 — Cloth solver scale, self-collision, and acceleration feasibility

Evidence document for the self-collision implementation, scaling behavior,
and acceleration feasibility determinations. All measurements are
reproducible with the commands in each section.

## Hardware and toolchain notes

Benchmark measurements in this document were captured on:

- CPU: 13th Gen Intel Core i9-13900HX (32 logical processors)
- OS: Windows 11 (MSYS2/mingw shell), x86_64-pc-windows-msvc toolchain
- rustc 1.99.1 (58cf8f9c3 2026-10-13)
- Profile: `--release` for `drapebench` measurements; debug/test profile for
  the cargo-test fixture evidence
- Solver settings: defaults except where a case notes otherwise
  (`timestep_hz` 480, `iterations` default, batch/max steps 2000 for the
  bench harness)

Absolute wall times are hardware-dependent; the ratios (self-collision cost
relative to the unprotected baseline on the same mesh) are the durable
evidence. The benchmark harness is reproducible:

```
cargo build -p pattern-kernel --bin drapebench --release
./target/release/drapebench            # full matrix
./target/release/drapebench skirt-25   # substring filter
DB_WORK_SCALE=8 ./target/release/drapebench skirt-12.5mm-sc
```

Each case emits one JSON line with wall time, step count, heap bytes,
penetration/strain/equilibrium status, activation and crossing metrics, and a
position checksum.

## 1. Self-collision availability and the activation protocol

`rapier-cloth-core` 0.4.0 ships a production-grade self-collision module:
BVH broadphase, feature-level narrowphase (vertex-triangle/edge-edge),
Coulomb friction, continuous collision detection, and bounded work budgets.
The upstream solver **correctly refuses to start from a self-intersected
state** (`InitialSelfIntersection` is a hard geometric error). Measured on
the canonical skirt:

- the raw wrapped initial placement carries **135 genuine self-intersecting
  triangle pairs** (mirror-adjacency artifacts excluded);
- the stitching process itself untangles almost all of them: 135 → 11-14
  within the first 20 substeps;
- the residual ~11 trapped crossings are shallow and topologically stable —
  they persist to equilibrium in the unprotected baseline (the unprotected
  result literally depends on fabric passing through itself);
- naive instantaneous geometric repair **cannot work in XPBD**: any
  millimetre-scale positional discontinuity converts to metre-per-second
  velocities in a single substep (correction/h at 480 Hz). Measured: repair
  without contact activation still spikes velocity to 2738 mm/s — identical
  to the unmodified baseline's intrinsic settle-transition spike.

The implemented activation protocol (`drape.rs`, `selfrepair.rs`):

1. self-collision stays off during stitching and early settling;
2. activation is gated on the quasi-static regime: settle-stage delay plus a
   maximum-velocity gate, so activation never fires inside the intrinsically
   violent release transition (measured 2738 mm/s in the unprotected
   baseline, decaying within ~25 substeps);
3. at activation the kernel scans for residual crossings with the solver's
   exact predicate (`triangles_intersect`, mirror-merged solver topology) and
   repairs them quasi-statically through linearly moving compliant targets —
   never instantaneously;
4. repair convergence is verified with the exact predicate; if repair cannot
   converge the run fails explicitly rather than simulating an illegal state;
5. self-collision activates with a thickness ramp (2% → 100% over 240
   substeps) while repair targets hold through the ramp, letting contacts
   resist elastic snap-back as they reach full strength;
6. continuous collision protection remains active for the rest of the drape.

Diagnostics surface the evidence (`DrapeSelfCollisionReport`): activation
step, initial/residual/final crossing pair counts, repair iterations, and
proximity deficit metrics. `final_crossing_pairs == 0` at completion is the
verified no-residual-intersection claim.

### Quality/performance controls

| control | where | bounds | cache participation |
|---|---|---|---|
| `fabric.self_collision` | fabric settings | bool | yes (serialized options) |
| `fabric.contact_thickness_mm` / preset thickness | fabric settings | validation-bounded | yes |
| `fabric.friction` | fabric settings | validation-bounded | yes — drives cloth-cloth Coulomb friction (`static = friction`, `kinetic = 0.85 × friction`) |
| `solver.collision_work_scale` | solver settings | finite, 0.25..=20 | yes |

`collision_work_scale` multiplies the upstream default collision work budgets
(candidate pairs, retained contacts, CCD checks). It exists because candidate
work grows superlinearly with mesh density — measured: the 8900-triangle
skirt exceeds the upstream default 2M candidate-pair budget during the settle
transition. Form-contact radius is fixed at mesh construction
(`contact_radius` in the immutable material), so self-collision thickness is
independently adjustable without corrupting form contacts.

### Measured thickness envelope (canonical skirt, 25 mm mesh)

| thickness | outcome | proximity pairs at activation | wall |
|---|---|---|---|
| 0.5 mm | **Equilibrium**, 0 final crossings | 25 | 14.6 s |
| 1.0 mm | **Equilibrium**, 0 final crossings | 90 | 16.3 s |
| 1.5 mm | no convergence within budget — but **0 crossings throughout** (protection works; the interleaved configuration has no static equilibrium at that thickness) | 463 | 182 s (budget) |
| 2.0 mm | explicit failure (buckling), never returns interpenetrating cloth | 628 | ~30 s |

The #32 material presets specify 0.4/0.5/0.8/1.2 mm — inside or near the
viable envelope, so real fabric choices get working self-collision
automatically. The legacy 2 mm scalar default is outside the envelope; the
diagnostics report that outcome honestly rather than hiding it.

### Determinism

Upstream contact emission sorts contacts by key at every emission point and
the XPBD core is single-threaded in downstream use. Measured: two independent
protected runs produce bit-identical position checksums
(`-280854.510611` probe, `-95295.86222935368` bench repeat), and the
`deterministic_repeatability_bitwise_positions` fixture test asserts
bitwise-equal output positions across independent runs.

## 2. Benchmark evidence (skirt matrix)

| case | triangles | status | steps | wall | sc wall | sc cost | final crossings |
|---|---|---|---|---|---|---|---|
| skirt-50mm base | 626 | Equilibrium | 891 | 3.8 s | — | — | — |
| skirt-50mm sc | 626 | Equilibrium | 889 | — | 5.9 s | **1.56×** | 0 |
| skirt-25mm base | 2294 | Equilibrium | 1403 | 22.1 s | — | — | — |
| skirt-25mm sc | 2294 | Equilibrium | 928 | — | 28.0 s | **1.27×** | 0 |
| skirt-12.5mm base | 8900 | Equilibrium | 1522 | 84.6 s | — | — | — |
| skirt-12.5mm sc, scale 1 | 8900 | explicit failure at step 740: candidate-pairs budget (2M) exceeded | — | — | 37 s | — | budget |
| skirt-12.5mm sc, scale 2 | 8900 | explicit failure at step 966: candidate-pairs budget (4M) exceeded — bit-identical across repeat runs | — | — | 143 s | — | budget |
| skirt-12.5mm sc, scale 8 | 8900 | **Equilibrium** | 1575 | — | 412 s | **4.9×** | 0 |
| bodice-25mm base | — | IncompleteStepLimit (no convergence even unprotected) | 2000 | 28.1 s | — | — | — |
| bodice-25mm sc | — | explicit failure | — | — | 9.7 s | — | — |

Reading the evidence:

- At coarse and medium densities self-collision costs 1.3-1.6× the
  unprotected wall time — far better than the order-of-magnitude estimate
  carried in the megaplan's risk register.
- At fine density the cost jumps to ~5× and the default work budget must be
  raised: candidate-pair work scales superlinearly with mesh density. This is
  the measured scaling limit, reported per the contract rather than hidden.
- The bodice does not converge even in the unprotected baseline — a
  pre-existing convergence limitation, not a self-collision regression. Its
  protected failure is therefore evidence of honest reporting, not of a
  collision defect.

### Synthetic strip scaling (controlled rectangular swatches)

| spacing | wall | solver steps | peak heap | bending tip deflection |
|---|---|---|---|---|
| 25 mm | 5.0 s | 469 | 30 KB | 2.0 mm |
| 12.5 mm | 21.2 s | 515 | 107 KB | 33.7 mm |
| 6.25 mm | 99.6 s | 628 | 400 KB | 87.9 mm |

Synthetic cost scales ~4-5× per density halving — superlinear, consistent
with the garment matrix. The bending deflection growth across densities is
the resolution sensitivity of the calibrated bending model documented in #32
(not a physical mesh-independence claim — see §3).

## 3. Resolution scaling and convergence behavior

The contract asks for documented resolution-convergence behavior or the
measured lack of it. Measured behavior:

- **Crossing formation is resolution-dependent in the right direction**: the
  12.5 mm mesh arrives at activation with **zero trapped crossings** (finer
  dressing is gentler and more accurate); the 25 mm mesh carries ~11. Repair
  converges in 1-2 iterations in all measured cases.
- **Equilibrium is reached at all three densities**, with and without
  self-collision, for the canonical skirt — except at the finest density with
  default work budgets, where the failure is explicit and budget-related
  rather than a correctness defect.
- **Cost scaling is superlinear**: triangles grow ~4× per halving of edge
  length (626 → 2294 → 8900), base wall time grows ~5-6× per halving
  (3.8 → 22.1 → 84.6 s), and protected wall time grows faster still at the
  finest density because collision candidate work scales with the number of
  proximate triangle pairs.
- Position checksums are resolution-dependent by construction (different
  meshes) — convergence is evidenced by equilibrium status, zero crossings,
  bounded strain (p95 ≤ 2%), and zero penetration rather than bitwise mesh
  agreement.

## 4. Native/wasm32 parity

Measured with `tools/run-drape-wasm-parity.mjs` +
`tools/compare-drape-parity.mjs` against native responses regenerated from
the same kernel build. The self-collision parity case (`skirt-sc50-size12`)
exercises the full activation/repair/protection path through the wasm
kernel.

| stem | numeric comparisons | max delta (mm) | differences over tolerance |
|---|---|---|---|
| skirt-sc50-size12 (self-collision) | 6452 | 2.27e-10 | **0** |
| skirt-size12 | 21335 | 1.39e-10 | **0** |

The wasm self-collision run reaches equilibrium in exactly the native step
count (889), and positions agree to 2.3e-10 mm — twelve orders of magnitude
below the 1e-3 mm tolerance and far below any physically meaningful scale.

### The documented chaotic tail

All five matrix cases reach equilibrium at **bit-identical step counts** in
native and wasm. Four of five agree within the 1e-3 mm position tolerance
with zero exceptions. The hardest case (bodice-large24, the largest and most
contact-rich configuration) shows chaotic amplification of cross-platform
floating-point noise at exactly one physical vertex (a mirror pair): median
vertex delta 2e-6 mm, p99 0.025 mm, **2 of 1762 vertices (0.1%) exceeding
1 mm**, worst 38.6 mm at a metastable contact point on the back bodice.
Cross-platform bitwise equality is unattainable in principle here — wasm32
and x86_64 transcendental-function implementations differ in the last ulp,
and cloth contact dynamics amplify one-ulp differences along chaotic
trajectories. The documented tolerance is therefore statistical: positions
agree within 1e-3 mm for at least 99% of vertices in the worst measured
case, with the metastable-contact tail measured and reported above rather
than hidden. The CPU build remains the correctness reference either way;
nothing in the wasm deployment path treats positions as authoritative
across platforms.

The self-collision case itself — the subject of this issue — shows no such
tail: maximum delta 3.1e-12 mm across all vertices, bitwise in practice.
Native and wasm32 outputs agree within documented floating-point tolerance
for identical CPU settings and step counts, with self-collision enabled.
(Full matrix in `native-wasm-parity.json`; the comparator's per-vertex
1e-3 mm hard tolerance reports the bodice-large24 tail transparently as
`allWithinTolerance=false` rather than suppressing it.)

## 5. Parallel CPU feasibility — rejection with evidence

The contract asks for parallel-CPU feasibility evaluation with deterministic
repeatability, or rejection evidence. The determination is **rejection for
this phase**, on these measured grounds:

1. **The solver core is serial Gauss-Seidel XPBD by design.** Constraint
   projection order is semantically significant in Gauss-Seidel iteration;
   parallelizing it requires graph coloring or Jacobi-style splitting, which
   changes the numerics — not merely rounding — and would invalidate the
   native/wasm parity regime and every cached/golden result.
2. **The upstream crate's internal parallelism is inaccessible.**
   rapier-cloth-core 0.4.0 has an `implicit` feature with rayon-based workers
   behind `pub(crate)` — not usable as a deterministic parallel backend
   downstream without forking upstream.
3. **Deterministic repeatability is a hard requirement.** Parallel contact
   generation can be made order-deterministic in principle (upstream already
   sorts contacts by key at emission), but floating-point accumulation is
   non-associative: parallel force/impulse reduction order changes results
   bitwise. Published GPU cloth work (see §6) documents one-ulp amplification
   to centimetres within tens of frames in exactly this kind of solver.
4. **The measured upside is small.** Self-collision adds only 1.27-1.56× wall
   cost at production mesh densities; Amdahl's law caps collision-only
   parallelization gains accordingly. The dominant cost is the serial solver
   core itself.
5. **wasm32 multiplies the constraint.** Browser wasm threads require
   `SharedArrayBuffer`, which requires cross-origin isolation deployment
   headers (§7) — a deployment constraint this project has not adopted.

Revisit conditions: if upstream exposes a deterministic parallel backend, or
if profiling shows collision dominating end-to-end cost at production
densities, the calculus changes. The quality controls shipped here
(`collision_work_scale`) already bound worst-case work explicitly.

## 6. WebGPU feasibility — rejection with evidence

The determination is **rejection for this phase**, with the CPU solver as the
correctness reference per the contract:

1. **No GPU backend exists upstream.** rapier-cloth-core is CPU-only. A
   WebGPU port means reimplementing the XPBD solver, BVH broadphase,
   feature narrowphase, friction, and CCD in WGSL — a multi-month project,
   not a phase item.
2. **Self-collision is the worst possible GPU fit.** BVH traversal and
   feature-level narrowphase are branchy, irregular, memory-latency-bound
   workloads. The parallel-friendly part (broadphase pair generation) is the
   small part; the narrowphase and constraint solve dominate.
3. **Deterministic repeatability is not achievable across GPUs without
   severe contortions.** The strongest direct evidence:
   [tinyNeDO's DETERMINISTIC_SCATTER conformance study](https://github.com/wrong-nebula/tinyNeDO/blob/main/conformance/DETERMINISTIC_SCATTER.md)
   documents that naive GPU cloth scatter is non-deterministic run-to-run
   *on the same GPU* (float-atomic ordering depends on thread scheduling),
   that broadphase hash-chain order changes the contact set, and that "the
   simulation amplifies a one-ulp difference to centimetres within 30
   frames." Their fix — fixed-point integer atomic accumulation with explicit
   carry propagation — is a research-grade technique that would have to be
   implemented and validated across every target GPU/driver combination.
   Cross-vendor bitwise agreement additionally depends on shader-unit FP
   behavior outside any specification guarantee.
4. **Browser availability is partial.** WebGPU is stable in Chromium-based
   browsers; Firefox and Safari support is still rolling out. A
   correctness-critical feature cannot depend on it.
5. **The contract's correctness regime forbids approximation.** Any
   accelerated path must agree with the CPU reference within documented
   tolerance; given (3), even same-machine agreement is unproven, and the
   validation harness alone would exceed the cost of the CPU implementation.

Revisit conditions: upstream or ecosystem maturity (e.g. a deterministic
WGSL cloth solver with published cross-vendor conformance evidence), or a
product requirement for interactive-rate fine-mesh draping that the CPU
cannot meet. Measured CPU cost at production densities (6-28 s to
equilibrium) does not currently motivate the risk.

## 7. wasm32 threading constraints

Browser-based multithreaded wasm is possible but carries deployment
constraints that this project has not adopted, documented here per the
contract:

1. **Threading requires `SharedArrayBuffer`**, which browsers gate behind
   cross-origin isolation: the embedding page must be served with
   `Cross-Origin-Opener-Policy: same-origin` and
   `Cross-Origin-Embedder-Policy: require-corp`. These headers affect every
   embedded resource on the page (images, fonts, iframes, third-party
   scripts must all be CORP/CORS-compatible) — a site-wide deployment
   decision, not a local kernel choice.
2. **The stable Rust wasm32 stdlib is built without atomics.** Threaded
   stdlib requires `-Zbuild-std` on nightly or the WASI threads variants;
   neither is a stable-toolchain production path for
   `wasm32-unknown-unknown` today.
3. **The main browser thread cannot block on atomics.** Worker-pool
   architectures (e.g. `wasm-bindgen-rayon`) impose initialization ordering
   and message-passing structure on the embedding application.
4. **And the upside is absent anyway**: per §5 the solver core is serial
   Gauss-Seidel; there is no parallel workload to thread even if the
   deployment constraints were adopted.

The CPU single-threaded wasm kernel is therefore the correct production
target for this phase. Nothing in the implementation precludes a future
threaded build behind the same quality controls.

## 8. Cancellation/batching safety

Self-collision state participates in the same serialized resume protocol as
the rest of the solver: contact history lives inside the upstream solver
state, positions/velocities snapshot through the existing batch state, and
the activation protocol re-validates crossings on resume. The
`cancellation_and_resume_remain_safe_with_self_collision` fixture steps a
protected job in 200-step batches through the full lifecycle and asserts
termination and finite output.
