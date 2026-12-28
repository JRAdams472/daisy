# Issue #40 evidence — concave seam-allowance inversion fix

Synthetic/canonical geometry renders of the piece boundary (black) and seam
allowance output (red), generated from kernel output directly. All data is
canonical pattern geometry — no personal measurement data.

## Captures

- `dart-mouth-before-centroid-heuristic.png` — trouser-front dart mouth as
  produced by the pre-fix centroid heuristic (encoded in the Matilda oracle
  fixtures). The two dart-leg allowances cross immediately at the dart
  mouth in a tight X: each leg's allowance passes through the opposite
  leg's fabric. Kernel probe measurement confirmed allowance segments
  inside the fabric body.
- `dart-mouth-fixed.png` — the same dart mouth after the fix. Each leg's
  allowance stays on its own void side, joining at the mouth lips. The
  crossing deep inside the slit is the documented narrow-void overlap
  (allowance width exceeds void width; the validation-contract issue owns
  overlap handling) — direction is correct everywhere.
- `trouser-front-dart-fixed.png` — wider view of the same fixed dart.
- `bodice-front-fixed.png` — bodice-front waist dart region after the fix.

## Numeric evidence

Per-piece comparison of the fixed kernel against the oracle fixtures:

| piece | differing straight segments | curve max diff |
|---|---|---|
| skirt-back/front (all fixtures) | 0 | 0.0000 |
| bodice-back | 0 | 0.0000 |
| bodice-front | dart-slit region only (count 11 vs 10) | 0.0000 |
| trouser-front | dart-slit region only (count 14 vs 15) | 0.0000 |
| trouser-back | dart-slit region only (count 18 vs 17) | 0.0000 |

Everything outside dart-slit concavities is bit-identical to the oracle;
curved-edge allowances are identical everywhere. Regression pins live in
`rust/crates/pattern-kernel/tests/seam_allowance_corrected.rs`, and the
canonical oracle comparison in `canonical_definitions.rs` documents the
surgical exemption.
