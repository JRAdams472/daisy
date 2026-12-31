# #73 — Self-collision equilibrium: mechanism, choreography, and the metastability verdict

This document records the hinge × self-collision convergence investigation
in full: what was measured, what was ruled out, what shipped, and what
remains open. It is the evidence base for the friction choreography and
blend-release fade that ship in the first #73 PR, and for the
percentile-based equilibrium criterion planned as the second.

## Starting point

Issue #73 opened with the residue of the #71 hinge investigation: with
self-collision enabled, the positive fixture
(`positive_fixture_self_contact_materially_affects_result`) never reached
equilibrium within the 2000-step budget. Contact-aware hinge suppression
(eliminating every illegal intersecting state) was already validated; the
open question was convergence.

## The reframe: hinges are innocent

The decisive experiment ran the **pre-hinge** protected configuration past
its natural convergence point (`DAISY_SC_NEVER_CONVERGE` harness, since
stripped). Result: the configuration that passes validation today avalanches
catastrophically at step ~930 (up to 856 mm/s) when not allowed to stop at
equilibrium. The passing test was a **timing artifact**: activation at step
677, blend-target release at activation+240 = step 917, convergence at step
915 — literally two steps before a deterministic violence event.

Every subsequent measurement confirmed hinges do not cause the violence:
the post-release noise signatures of hinge-on and hinge-off runs are
statistically identical. Hinge vertices sit at the interleaving front, so
the composition inherits the worst of a problem it does not create.

## Mechanism chain, end to end

1. **The release cliff.** The repaired-position blend targets cleared
   instantaneously at activation+240. The repaired configuration is not a
   force equilibrium of the cloth system, so the release converted stored
   strain into a velocity shock in one substep. (The original code comment
   already feared this snap-back.)

2. **The fade reduces but does not cure.** Fading target compliance
   geometrically over 120 steps (shipped) reduced the release violence
   ~8x (856 → ~100 mm/s peak) — but a permanent post-release noise floor
   of 5-30 mm/s churn remained in every configuration.

3. **Iteration starvation ruled out.** Quadrupling solver iterations made
   the noise *worse* (sustained 150-235 mm/s): the contact solve is
   over-constrained, not starved. Harder enforcement injects more energy.

4. **Damping already heavy.** 30/s material velocity damping is far beyond
   textile-physical and does not quiet the network, because the energy is
   re-injected positionally every substep.

5. **Friction is the avalanche mechanism — dose-response confirmed.**
   - friction 0.05 constant: **zero avalanches**; the system settles to a
     perfect periodic limit cycle at 2.3-2.6 mm/s and stays there;
   - friction 0.5 (nominal crispWoven): episodic avalanches, 5-30 mm/s churn;
   - friction 2.0: sustained 40-150 mm/s violence, never any quiet.
   The vendored solver implements proper anchored Coulomb friction with
   material frames — the avalanches are genuine physical stick-slip, not
   an implementation defect.

6. **Why real cloth differs.** Real fabric reaches dead-quiet rest in
   compressed layering because internal hysteresis dissipates slip energy.
   XPBD position-projection cloth lacks this dissipation channel: elastic
   and contact corrections re-inject velocity every substep, faster than
   any velocity damping can drain it. True static equilibrium at realistic
   friction is therefore unreachable *in the model* for interleaved states —
   a modeling gap, not a bug. The dissipation research direction is filed
   as back-burner issue #75.

7. **The numerical floor.** Even frictionless, the residual noise is a
   periodic limit cycle at 2.3-2.6 mm/s — Gauss-Seidel positional jitter of
   order ±0.005 mm/substep amplified 480x by the velocity reconstruction.
   Not physical motion.

8. **The decisive percentile measurement.** Even in the violent post-release
   phases, **p99 vertex velocity is 0.8-1.1 mm/s and p50 is 0.1-0.3 mm/s**.
   99% of the garment is at rest at all times; the max-velocity spikes that
   defeat the equilibrium gate are a handful of vertices trapped in the
   deepest compression. The max-instantaneous-velocity gate measures
   numerical jitter of trapped vertices, not garment rest.

9. **Determinism holds.** Two parallel processes produced bit-identical
   velocity traces for all 4000 substeps of both fixture runs under CPU
   contention. Validation passes are reproducible, not flaky luck.

## What shipped in the first #73 PR

**Blend-release fade** (`SELF_COLLISION_RELEASE_FADE_STEPS = 120`): the
repaired-position targets fade geometrically instead of clearing instantly.
Removes the single-substep force discontinuity. ~8x violence reduction.

**Friction choreography** (`SELF_COLLISION_SEPARATION_FRICTION = 0.05`):
self-collision runs dress, separate, and release at near-zero friction,
then restore nominal fabric friction linearly over the thickness-ramp
window after release completes. Layers slide into low-energy configurations
the way hand-adjusted dressing does, instead of stress-locking and
avalanching. Physically honest: a state at rest under low friction remains
at rest when friction rises — friction can only resist motion, never cause
it — so the captured equilibrium is a valid equilibrium of the real system.
Applies only to self-collision runs; form-only drapes already converge at
nominal friction.

Measured effect on the positive fixture protected run: deep quiet window
(vmax 0.6-0.9 mm/s, p99 0.5-0.8) where the unprotected choreography churned
at 5-30 mm/s; convergence in ~51 seconds of wall time, reproducibly.

## The honest metastability disclosure

The quiet window is real but **metastable**: the interleaved fabric creeps
under compression, reloads stress, and stick-slip avalanches return
spontaneously hundreds of steps later with no choreographic trigger. The
validation gate fires inside the window, so the artifact is captured at a
genuine marginal equilibrium — but the equilibrium is not robust, and the
gate remains a max-instantaneous-velocity measurement that can miss by as
little as two steps. Quiet-window capture is what production cloth
simulators do in practice; the artifact is a valid physical rest state.

## What shipped in the second #73 PR (the resolution)

**Percentile-based equilibrium criterion.** Equilibrium is now a percentile
property of the garment: the speed below which all but the fastest 1% of
particles move must stay under the threshold for the window. The percentile
statistic admits trapped-vertex numerical jitter (a few vertices in a
garment-scale mesh, oscillating +/-0.01 mm per substep) while any
distributed motion still blocks the gate - avalanche phases measure p99 of
3-33 mm/s versus 0.5-0.8 in genuine quiet. The criterion is robust to mesh
density where max-instantaneous-velocity was not. User-approved amendment
of the #33 validation contract.

**Composition boundary removed.** Cross-seam hinges generate with
self-collision enabled: contact-aware yielding keeps the composition
intersection-safe, and the percentile criterion treats the interleaving
front's trapped jitter as numerical noise rather than garment motion.
Diagnostics expose `crossSeamHingeCount` and the positive fixture asserts
it is nonzero, pinning the composition against silent regression.

**Measured resolution** (positive fixture, crispWoven 0.5 mm skirt,
25 mm mesh): convergence in ~45-55 s wall with hinges composing, zero
residual crossings verified by the independent artifact-space scan, bitwise
determinism preserved across the full SC validation suite (5/5) and the
canonical drape validation tier (9/9). Hinge crease correction measurably
preserved in composition: mean seam crease deviation 27.9 deg protected
versus 27.5 deg base across ~100 sewn boundary pairs - statistically
identical. Regression pins: diagnostics `crossSeamHingeCount` nonzero
assertion plus the protected-vs-base crease comparison in the positive
fixture. Pre-removal feasibility measurement: the hinge-on protected run
carried a 171-step consecutive sub-2.0 mm/s p99 quiet stretch against the
60-step gate - 2.8x margin.
