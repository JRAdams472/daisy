# N8 cloth mesh and stitch topology evidence

Synthetic-data evidence for issue #26. The size12 and large24 profiles are
fixture measurements, not personal measurements. Full cloth responses and
pretty-printed artifacts are generated under `target/cloth-evidence/` and are
intentionally not committed because they are large. The committed files here
are the compact metrics needed to review the contract; compact golden topology
fixtures live in `rust/crates/pattern-kernel/tests/cloth_fixtures/`.

## Machine-readable results

- `native-summary.json` records native generation time, response size, mesh
  statistics, stitch counts, collision-probe counts, and dependency-validation
  diagnostics for canonical bodice/skirt at both synthetic profiles.
- `wasm-timing.json` records seven wasm32 release iterations per case after one
  warmup. In this capture the slowest mean was 20.53 ms and the slowest single
  run was 24.30 ms. Responses ranged from about 0.91 MB to 1.37 MB, below the
  4 MB kernel work boundary.
- `native-wasm-parity.json` compares native and wasm responses at a 0.000001 mm
  numeric tolerance. Every compared numeric value was within tolerance; the
  largest raw delta was 3.20e-14 mm. The response-length diagnostic
  `diagnostics.artifactJsonBytes` is explicitly excluded because serde's
  shortest-round-trip float text can differ in length even when all compared
  geometric values agree within tolerance.

## Mesh-quality snapshot

Minimum triangle angles in the final capture were 2.70 degrees or higher across
all canonical pieces and profiles. Dense non-feature curve samples are
simplified to boundary chords within 0.5 mm while exact named points, edge
transitions, stitch positions, and dart features remain fixed. Non-feature
boundary samples closer than 0.75 mm to exact feature/corner/dart/stitch
vertices are merged before triangulation to avoid slivers; required feature
vertices themselves are not merged away. These are topology-quality and
mesh-discretization tolerances, not changes to source pattern geometry.

## Dependency decision

`spade` 2.15.1 is used for boundary-conforming constrained Delaunay
triangulation over exact boundary/feature vertices plus a deterministic
interior lattice. Spade Steiner refinement is intentionally not used because
platform-sensitive insertion decisions changed native/wasm topology during
evaluation. `rapier-cloth-core` 0.4.0 with `default-features = false` and
`f64` consumes the generated mesh, material axes, directional edge-compliance
scaling, hinge scaling, and stitch correspondence in validation.

The optional implicit-shell feature compile probes passed for native f64 and
wasm32 during evaluation, but that feature is not committed: its faer/gemm
transitive tree imported unmaintained `paste` 1.0.15 and failed the strict
`cargo audit --deny warnings` gate. N9 therefore starts from the validated
portable XPBD path. Independent shear is documented as approximated by
directional edge compliance rather than a calibrated continuum shear parameter.

Regenerate with:

```sh
cargo run --release -p pattern-kernel --bin cloth_evidence -- target/cloth-evidence
cd clients/web && npm run build:kernel
cd ../..
node tools/benchmark-cloth-wasm.mjs target/cloth-evidence/wasm-timing.json
node tools/compare-preview-parity.mjs target/cloth-evidence target/cloth-evidence/native-wasm-parity.json
python tools/generate_cloth_fixtures.py target/cloth-evidence rust/crates/pattern-kernel/tests/cloth_fixtures
```
