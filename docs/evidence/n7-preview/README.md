# N7 geometric preview evidence

Synthetic-data evidence for issue #25. The size12 and large24 profiles are
fixture measurements, not personal measurements. The full response and OBJ
artifacts are generated under `target/preview-evidence/` and are intentionally
not committed because the response meshes are large. The committed files here
are the compact metrics and visual captures needed to review the contract.

These images are fast geometric approximations. They are not cloth drape or
physical truth. Shoulder correspondence is exact only after the bounded
alignment field reported in the response diagnostics.

## Visual captures

- `bodice-size12.png` and `bodice-large24.png` show front, side, and back
  views of the bodice preview for both synthetic profiles.
- `skirt-size12.png` and `skirt-large24.png` show the same views for the
  canonical skirt.

## Machine-readable results

- `native-summary.json` records native generation time, response size, piece
  counts, triangle counts, and post-alignment seam correspondence distances.
- `wasm-timing.json` records 12 wasm32 release iterations per case. The
  slowest mean was 38.76 ms and the slowest single run was 42.98 ms in this
  capture, both below the 500 ms target.
- `native-wasm-parity.json` compares full native and wasm responses at a
  0.000001 mm tolerance. Every compared numeric value was within tolerance;
  the largest raw delta was 1.14e-13 mm.

Regenerate with:

```sh
cargo run --release -p pattern-kernel --bin preview_evidence -- target/preview-evidence
cd clients/web && npm run build:kernel
cd ../..
node tools/benchmark-preview-wasm.mjs target/preview-evidence/wasm-timing.json
node tools/compare-preview-parity.mjs target/preview-evidence target/preview-evidence/native-wasm-parity.json
python tools/render_preview.py target/preview-evidence target/preview-evidence/renders
```
