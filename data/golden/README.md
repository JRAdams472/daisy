# Golden op fixtures

`ops-size12.json` and `ops-large.json` are the authoritative op-reproduction
artifacts required by the specification (section 4): every point position
produced by the v1 platform for each op, at the size-12 measurement profile
and one large-size profile (sizeIndex 24, which exercises the size banding
in the sleeve, bodice, and trouser generators).

Each case records the base block, the measurement profile, the op
invocations, and every labeled point position of the evaluated result.
`rust/crates/pattern-kernel/tests/ops_golden.rs` replays every case through
the kernel and requires all fixture positions to reproduce within 0.05 mm.

## Regenerating

The oracle is the archived v1 implementation. Copy
`tools/extract-ops-golden.test.ts` into the v1 checkout under
`src/design/__tests__/`, update its output paths, and run it with vitest.
Commit the regenerated files together with the kernel test result.

## Roles-targeted shiftPoints

v1 `shiftPoints` is label-targeted; Daisy is roles-targeted by design
(schema decision 1). The `shift-points-hem` case stores the Daisy
invocation in `ops` for replay; the extraction script's `v1Ops` field
records the oracle invocation over the exact labels the Daisy role scope
resolves to. Both produce identical geometry.

## Documented divergence

In v1, `slit` after `boxPleat` is a no-op because v1 detects the hem edge
by mean-y ambiguity. Daisy detects the hem through point roles plus
boundary adjacency (ADR 0003), so the `box-then-slit` case intentionally
produces the slit in Daisy where v1 produced none. Fixture comparison
still holds because the slit does not move any boxPleat output points.
