# 0004 - Two-mode 3D preview and cloth draping

Date: 2026-12-26

## Status

Accepted for the revised 3D preview plan. Supersedes the parts of the draft
megaplan that treated cloth simulation as only a distant optional extension
and the S1 follow-up wording that assumed dart-aware projection alone could
produce accurate shoulder geometry.

## Context

The S1 spike showed that the deterministic projection model is useful but
limited. Side seams coincide under a shared width model and wasm performance
is strong. Shoulder seams do not. The shoulder-neck region is not well
represented as independent horizontal cross-sections, so front and back pieces
project to incompatible depth positions even when dart width is removed
locally.

A follow-up experiment rotated shoulder-dart geometry in the flat pattern.
Partial rotation moved some planar endpoints, but it did not remove the depth
mismatch. Stronger rotation damaged the side seam and opened visible tears.
The dominant problem is the projection model, not a small missing dart
correction.

The user has since made cloth draping over a solid dress form a central product
goal. They approved two distinct modes: a fast geometric preview with a 500 ms
budget and an asynchronous accurate mode for which minutes are acceptable in
final-quality rendering.

Research into existing systems found that game engines commonly use XPBD or
related position-based cloth constraints with collision volumes, pins,
attachments, and artist-authored initial meshes. Those systems normally do not
sew arbitrary flat pattern pieces automatically. GarmentCode and NVIDIA Warp
are closer to the garment problem, but the GarmentCode Warp fork is limited to
non-commercial research/evaluation use, and the stack requires Python plus a
native runtime. Current upstream Warp is Apache 2.0, yet still does not fit
Daisy's portable Rust native+wasm kernel boundary.

`rapier-cloth-core` is a promising Rust solver foundation. It is MIT-licensed,
compiles for wasm32 in a local check, supports f64, provides fixed-topology
triangle cloth, stretch and bending constraints, stitches, pins/targets, and
collision interfaces. It is young and must pass project-specific validation
before permanent adoption. A release-mode microbenchmark on a 32 by 32 cloth
measured about 1.96 ms per native solver step and 2.24 ms per wasm solver step
without self-collision. Enabling self-collision raised those numbers to about
17.02 ms and 19.33 ms. A static drape requires many steps, so physical draping
cannot honestly fit the fast interactive budget.

## Decision

- Daisy has two 3D modes with separate contracts:
  - **fast geometric preview**, approximate and deterministic, with a 500 ms
    wasm32 per-garment budget including serialization;
  - **accurate cloth drape**, asynchronous and physically constrained, with
    runtime reported as evidence. Minutes are acceptable for final-quality
    output.
- The fast mode is visualization feedback and an initial-placement aid. It
  must be labeled as approximate in user-facing surfaces and diagnostics. It
  must not be presented as physical fit validation.
- The accurate mode treats the dress form as a solid collision volume. Fabric
  is not projected onto the form surface as the final answer.
- Accurate-mode rest geometry comes from the flat sewing pattern. Piece meshes
  must be boundary-conforming and must preserve seam, dart, fold, neckline,
  armscye, hem, and waistline topology closely enough for stitch constraints.
- Dart intake legs are stitched as cloth constraints. Darts are not modelled
  as width subtraction in the accurate pipeline.
- Side and shoulder seams are stitched as cloth constraints. Unequal lengths
  and intentional ease need explicit deterministic correspondence rather than
  sample-count coincidence.
- The portable CPU correctness reference lives in Rust and compiles to native
  and wasm32. Python, CUDA, NVIDIA hardware, and remote GPU services are not
  production requirements.
- `rapier-cloth-core` is approved as the initial solver candidate for the
  accurate-mode spike, subject to N8/N9 validation. If it fails, Daisy
  implements the required XPBD subset in the kernel instead of adding a
  Python or engine-specific runtime.
- `spade` is approved as the initial constrained-triangulation candidate for
  cloth meshing, subject to the same project validation.
- Optional future acceleration, including WebGPU, must reproduce the portable
  CPU reference within documented tolerance. Acceleration cannot change the
  meaning of the result.
- Canonical millimetres remain the API, storage, evidence, and garment
  geometry unit. If a solver expects SI units, conversion happens at a
  documented solver boundary and is not exposed as a second garment unit.
- Accurate-mode execution must be stepwise and cancellation-friendly so the
  client can report progress and avoid blocking the browser. Solver settings,
  mesh resolution, fabric settings, pattern revision, and measurement profile
  participate in cache identity.
- No schema amendment is approved by this ADR. Existing roles, `dartIntakes`,
  and `dartFolds` are the inputs. If implementation cannot derive unambiguous
  stitch topology from them, work stops for an explicit schema-convention
  decision.

## Consequences

- The former 50 ms performance target is replaced. Fast geometric work uses
  500 ms. Accurate cloth work is asynchronous and measured instead of being
  forced into an interactive frame budget.
- N7 can productionize a useful approximate preview without pretending it is
  cloth. N8 and N9 carry the physically meaningful representation and solver.
- Correct garment meshing and stitch topology become first-class kernel work.
  The existing rectangular retessellation prototype is not sufficient for the
  accurate mode because it does not guarantee boundary-conforming dart and
  seam vertices.
- The client needs asynchronous compute, progress, cancellation, and cache
  behavior for accurate mode. A synchronous wasm call is acceptable only for
  the fast path.
- Self-collision is a quality and performance milestone rather than an
  assumption of the first accurate-mode slice.
- Dependency risk is explicit. `rapier-cloth-core` and `spade` must be pinned,
  audited, covered by project tests, and replaceable if they fail Daisy's
  determinism, wasm, or geometry contracts.
