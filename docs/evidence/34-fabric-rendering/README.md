# #34 — Fabric weave rendering and render-mesh separation: evidence

Evidence for the post-N10 visual fabric-quality contract. All captures use
synthetic fixture data only. Rendering is visual-only: no physics, cache
semantics, garment topology, or pattern meaning is affected.

## Architecture

```
kernel artifact                    web client
─────────────                      ─────────────────────────────────────
DrapedInstanceMesh                 Preview3DPanel
  positions_mm      ──────────►      fabricVisual state (visual-only,
  triangles                          never enters kernel requests)
  uvs_mm          ──────────►      meshbuild.ts
  warp_axis_uv    ──────────►        uvsMm / warpAxisUv per piece
                                     (non-finite data degrades to null)
                                   Viewer3D.tsx
                                     weaveEligibility() per piece
                                     ├─ eligible ─► createWeaveMaterial()
                                     │   procedural plain/twill/satin GLSL
                                     │   injected into MeshStandardMaterial
                                     └─ fallback ─► solid MeshStandardMaterial
                                         (documented, never a guess)
```

## WS1 — visual-only contract, cache separation

`clients/web/src/preview3d/fabricVisual.ts` defines the visual fabric
appearance contract separately from `DrapeFabricSettings`:

- visual-only fields: family, threadsPerMm, crimpStrength, roughness,
  sheenStrength, colorHex, weaveEnabled, edgeThicknessMm;
- bounded validation: thread count 1..120/mm, dimensionless 0..1 scales,
  `#rrggbb` color, edge thickness 0..3mm — rejects non-finite/excessive
  values with named problems (negative tests in `fabricVisual.test.ts`);
- cache separation is structural, not just conventional: kernel requests are
  built in the controller from pattern/evaluation/cloth/drape settings only.
  Visual settings never enter `setInputs`, so the serialized cache key cannot
  observe them. `visualSettingsAffectKernelRequest()` exists as a tripwire
  pinned in tests.

## WS2/WS3 — procedural weave, orientation, mirrored pieces

The weave is closed-form GLSL in flat-pattern millimetre space — no texture
assets, no loops beyond compile-time bounds. Families: plain (alternating
interlacing), 2/1 twill (diagonal step), 4/1 satin (scrambled sparse
interlacing). A sinusoidal thread-crown height field perturbs the shading
normal through screen-space derivative tangents.

Orientation: the kernel emits `warp_axis_uv` (unit-length grainline direction
in flat-pattern UV space) per piece. Mirrored instances keep the **source
frame** UVs and axis — the UV mapping travels with the cloth, so the weave
mirrors exactly like real mirror-cut fabric (kernel field documentation and
`sed`-level artifact assertions in `tests/drape.rs::assert_uv_provenance`).

Fallback triggers, all covered by unit tests: missing UVs, non-finite UVs
(degraded in meshbuild), missing/degenerate warp axis, weave disabled,
shader compile failure (runtime hardening in Viewer3D), fast preview meshes
(no UVs by construction).

## WS4 — anisotropic sheen

Roughness drops when the view direction aligns with the warp tangent —
the satin/twill highlight follows the grain. Strength is bounded 0..1 in
the visual contract. Where the program cannot compile, the surface flips
permanently to solid materials (component test simulates the driver error
through the capturable `debug.onShaderError` hook).

## WS5 — fast-mode honesty

The N7 fast preview parameterization is rows×columns over the piece bounding
box, not flat-pattern UVs. Rather than pretend, fast mode renders solid
color and the status line declares it: "weave detail needs flat-pattern
UVs, so the fast preview renders in solid color". The note clears once
accurate results carry UVs. Panel tests pin both directions.

## WS6 — higher-resolution render mesh: evaluation (deferred)

The contract permits implement-or-evaluate. Evaluation outcome: **deferred,
with binding invariants recorded** for a future contract.

Facts:
- The accurate mesh already renders with smooth interpolated normals
  (`computeSmoothNormals`), so shading faceting is absent at production
  densities; residual faceting is silhouette-only.
- Correct subdivision on this data is harder than stock Loop: pieces are
  open surfaces with boundary edges, dart openings routed into the boundary,
  merged mirror-centre vertices, and seam/dart readability requirements.
  Boundary-preserving subdivision rules plus crease handling at dart
  openings is the correctness-critical 80% of the work, not the subdivision
  kernel itself.
- The negative case warns against presenting smoothing as simulation
  accuracy. Silhouette smoothing is precisely the kind of visual change a
  user could misread as fit truth, so the labeling burden is real.

Recorded binding invariants for the future implementation: pure function of
the frozen artifact mesh; piece identity, per-vertex UVs (subdivided by the
same weights), and provenance carried through; bounded depth (≤2 levels);
never fed back as solver input; labeled as presentation in the UI.

Solver-geometry integrity today: render meshes are copies in new typed
arrays; nothing mutates artifact positions. The bullet-6 base requirement is
met without subdivision.

## WS7 — visual thickness / topstitch: evaluation (deferred)

Conditional in the contract ("when present… where existing topology
supports"). Evaluation outcome: **deferred**.

Facts:
- `edgeThicknessMm` exists in the visual contract (bounded 0..3mm) but no
  honest implementation is available from current topology: single-surface
  cloth has no solid edge geometry, and extruding boundary edges without
  seam-join information produces visible cracks at stitch lines — worse than
  no thickness.
- Topstitch placement needs seam curves in the accurate artifact. The fast
  preview carries seam vertex indices, but the accurate artifact does not
  yet export stitch-line provenance — that additive artifact extension is
  the honest prerequisite and belongs to a focused follow-up rather than
  being smuggled into a rendering contract.

Both are small, well-scoped follow-ups with the prerequisites now recorded.

## Negative-case coverage map

| negative case | coverage |
|---|---|
| missing/malformed/non-finite UVs → solid fallback | `fabricVisual.test.ts` meshbuild + eligibility cases |
| mirrored pieces not reversing weave unintentionally | kernel `assert_uv_provenance` + shader UV-space sampling |
| shader compile failure → clean fallback | viewer3d component test through `onShaderError` |
| excessive thread counts / invalid scales / malformed settings | `validateFabricVisualSettings` negative tests |
| visual settings excluded from physics cache identity | structural separation + tripwire test |
| no external assets | weave is closed-form GLSL; `weaveShaderSource` test asserts no texture lookups |

## WS8 — browser evidence, performance, bundle

### Browser captures (synthetic fixture: basic skirt block, standard size 12)

| capture | shows |
|---|---|
| `01-fast-preview-solid-fallback.png` | fast geometric preview with weave enabled: solid color + status line declaring "weave detail needs flat-pattern UVs, so the fast preview renders in solid color" — honest fallback |
| `02-accurate-plain-weave.png` | accurate drape, plain weave, natural garment zoom — fabric reads as fine cloth texture, no moiré |
| `02b-plain-weave-closeup.png` | plain weave at close zoom — checkerboard interlacing resolved |
| `03-accurate-twill-weave.png` | twill family at the same zoom — diagonal structure visible; status still "Accurate drape complete" after family switch: live evidence that visual settings never re-drape or invalidate physics caches |
| `04-accurate-satin-weave.png` | satin family — longer floats, lustrous character |
| `05-satin-weave-closeup.png` | satin closeup |
| `06-accurate-weave-disabled-solid.png` | weave disabled — documented solid fallback, fabric color honored |

`capture-log.json` records `fastPreviewFallbackDeclared: true` and
`twillSwitchKeepsAccurateResult: true` — both machine-checked in the capture
script itself. Regenerate with `node scripts/capture-n34-evidence.mjs`
against a running dev server.

### Shader iteration record (honest evidence of the visual design)

The first shader iteration aliased badly: real-scale thread frequencies
(1.2-3 threads/mm) are unresolvable at garment zoom (roughly 1 mm/pixel),
producing moiré swirl rings — physically correct scale, visually false
texture. The shipped shader uses derivative-based anti-aliasing
(`fwidth` footprint fade): the pattern resolves into visible thread
structure when the view is close enough to support it and dissolves into
flat cloth at distance, matching how real fabric photographs. Family
character at garment distance is carried by differentiated sheen response
(satin lustrous, twill medium, plain matte), again mirroring real cloth.

### Performance

`weave-performance.json` (headless SwiftShader — a CPU rasterizer, so the
worst-case upper bound): median frame time 6.9 ms with weave on, 6.9 ms
with weave off, delta 0 ms across 220 orbiting frames. The procedural weave
is a handful of closed-form arithmetic ops in the fragment shader; its cost
is noise even without a GPU.

### Bundle impact

| chunk | this branch | N10 documented baseline | delta |
|---|---|---|---|
| index initial chunk | 813.63 kB / 294.19 kB gzip | 801.91 kB / 290.07 kB gzip | **+11.7 kB / +4.1 kB gzip** |
| three.js chunks | unchanged (lazy) | ~749 kB / ~191 kB gzip lazy | 0 |

The delta is the weave shader factory, validation, and panel controls —
well inside any reasonable regression budget; no user decision needed.

### Accessibility

New controls are native labeled inputs: "Weave detail" checkbox with visible
text, weave family `<select>` with `aria-label` plus visible label, fabric
color `<input type="color">` inside its label. Keyboard interaction is native.
Fallback states are communicated in text in the status line — never
color-only. The controls sit in the existing toolbar landmark.

## Solver-geometry integrity note

Investigation during this work surfaced a pre-existing winding double-flip:
the accurate artifact already flips mirrored-instance triangle winding at
kernel emission, and meshbuild flips again. It is visually benign because
the viewer materials are double-sided and three.js corrects shading normals
by face direction, so lighting is correct either way — but the coupling is
fragile and worth a dedicated cleanup. Not changed in this contract because
the winding is load-bearing for existing fast-path rendering and the visual
output is verifiably correct as-is; recorded here as follow-up material.
