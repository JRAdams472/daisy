/** Procedural weave materials (#34). Generates fabric microdetail in the
 * fragment shader from flat-pattern UV coordinates — no external texture
 * assets. The weave pattern is computed analytically per family (plain,
 * twill, satin) and perturbs the surface normal; directional sheen scales
 * with the warp direction where the pipeline supports it.
 *
 * Orientation contract: UVs are flat-pattern millimetre coordinates, and
 * `warpAxisUv` is the grainline direction in that space. Mirrored pieces
 * keep source-frame UVs, so the weave mirrors exactly like real mirror-cut
 * cloth — deterministic by construction.
 *
 * Fallback contract: missing UVs, missing warp axis, malformed settings, or
 * shader compile failure produce the documented solid-color material rather
 * than a blank garment or a shader error. */

import type { FabricVisualSettings } from './fabricVisual';

export interface WeaveOrientation {
  warpAxisUv: { x: number; y: number };
}

/** Fragment-shader weave logic in GLSL. Everything is a closed-form
 * function of the UV thread coordinates — no texture lookups, no loops
 * beyond compile-time constant bounds. */
const WEAVE_GLSL = `
uniform float uThreadsPerMm;
uniform float uCrimpStrength;
uniform float uSheenStrength;
uniform vec2 uWarpAxis;
uniform float uFamily;

// Interlacing pattern: returns warp-dominance in 0..1 for the thread cell.
float weaveDominance(vec2 cell, float family) {
  float cx = floor(cell.x);
  float cy = floor(cell.y);
  if (family < 0.5) {
    // plain: strict alternating over/under
    return mod(cx + cy, 2.0);
  } else if (family < 1.5) {
    // 2/1 twill: diagonal step, warp dominant for two of three cells
    float step = mod(cx - cy, 3.0);
    return step < 1.5 ? 1.0 : 0.0;
  }
  // 4/1 satin: sparse interlacing with scrambled step avoids visible twill line
  float step = mod(cx * 2.0 + cy, 5.0);
  return step < 4.0 ? 1.0 : 0.0;
}

// Thread-profile height field: sinusoidal crown across each thread,
// modulated by which yarn system is on top.
float weaveHeight(vec2 uvMm) {
  vec2 t = uvMm * uThreadsPerMm;
  vec2 cell = vec2(t.x, t.y);
  float dom = weaveDominance(cell, uFamily);
  vec2 f = fract(t);
  float warpCrown = sin(3.14159265 * f.x);
  float weftCrown = sin(3.14159265 * f.y);
  return mix(weftCrown, warpCrown, dom) * 0.5 + 0.25 * warpCrown * weftCrown;
}

vec3 weavePerturbNormal(vec3 normal, vec3 tangentW, vec3 tangentV, vec2 uvMm) {
  float e = 0.35 / max(uThreadsPerMm, 0.2);
  float h0 = weaveHeight(uvMm);
  float hx = weaveHeight(uvMm + vec2(e, 0.0));
  float hy = weaveHeight(uvMm + vec2(0.0, e));
  vec2 grad = vec2(hx - h0, hy - h0) / max(e, 1e-4) * uCrimpStrength * 0.14;
  // Anti-aliasing: when the thread frequency approaches the pixel frequency
  // the unfiltered pattern moirés into swirl artifacts that read as neither
  // cloth nor weave. Fade the perturbation out as the screen-space footprint
  // of one thread cell grows past a fraction of a pixel; the weave then
  // dissolves into flat fabric at distance instead of aliasing, and resolves
  // into visible thread structure when the view is close enough to support it.
  vec2 t = uvMm * uThreadsPerMm;
  float footprint = max(fwidth(t.x), fwidth(t.y));
  float aa = clamp(1.15 - footprint * 1.15, 0.0, 1.0);
  grad *= aa;
  vec3 n = normalize(normal - tangentW * grad.x - tangentV * grad.y);
  return n;
}

// Tone response: interlacing dominance also modulates the diffuse thread
// color slightly, which is what makes plain/twill/satin read as different
// cloths at a glance rather than as identical-height noise. Anti-aliased
// by the same footprint logic so distant fabric stays flat.
vec3 weaveTint(vec3 baseColor, vec2 uvMm) {
  vec2 t = uvMm * uThreadsPerMm;
  float dom = weaveDominance(t, uFamily);
  vec2 f = fract(t);
  float warpCrown = sin(3.14159265 * f.x);
  float weftCrown = sin(3.14159265 * f.y);
  float thread = mix(weftCrown, warpCrown, dom);
  float footprint = max(fwidth(t.x), fwidth(t.y));
  float aa = clamp(1.15 - footprint * 1.15, 0.0, 1.0);
  // Warp-dominant cells read fractionally lighter (yarn crown catches light)
  // — the signed modulation is small enough to stay cloth-like.
  float shade = (thread - 0.5) * 0.34 * aa + (dom - 0.5) * 0.10 * aa;
  return baseColor * (1.0 + shade);
}
`;

export interface WeaveMaterialParts {
  vertexShaderPreamble: string;
  fragmentPreamble: string;
}

/** Build the GLSL injection pieces. Exported for unit testing without a
 * WebGL context. */
export function weaveShaderSource(): string {
  return WEAVE_GLSL;
}

/** Normalize the warp axis; returns null when the axis is degenerate or
 * non-finite — callers fall back to solid color. */
export function normalizeWarpAxis(axis: { x: number; y: number } | null): { x: number; y: number } | null {
  if (!axis) return null;
  const length = Math.hypot(axis.x, axis.y);
  if (!Number.isFinite(length) || length < 1e-9) return null;
  return { x: axis.x / length, y: axis.y / length };
}

export const WEAVE_FAMILY_INDEX: Record<FabricVisualSettings['family'], number> = {
  plain: 0,
  twill: 1,
  satin: 2,
};

/** Decide whether weave rendering is possible for a mesh. The fallback is
 * explicit and documented rather than a silent orientation guess. */
export function weaveEligibility(input: {
  uvsMm: Float32Array | null;
  warpAxisUv: { x: number; y: number } | null;
  settings: FabricVisualSettings;
}): { eligible: true; warpAxis: { x: number; y: number } } | { eligible: false; reason: string } {
  if (!input.settings.weaveEnabled) {
    return { eligible: false, reason: 'weave detail disabled in visual settings' };
  }
  if (!input.uvsMm) {
    return { eligible: false, reason: 'mesh carries no flat-pattern UV coordinates' };
  }
  const warpAxis = normalizeWarpAxis(input.warpAxisUv);
  if (!warpAxis) {
    return { eligible: false, reason: 'mesh carries no usable warp direction' };
  }
  return { eligible: true, warpAxis };
}

/** Minimal structural type for the three.js namespace pieces this module
 * uses — avoids a hard import so unit tests run in node without WebGL. */
interface ThreeLike {
  MeshStandardMaterial: new (params: Record<string, unknown>) => unknown;
  Color: new (hex: string) => unknown;
  Vector2: new (x: number, y: number) => unknown;
}

interface InjectableMaterial {
  onBeforeCompile: (shader: {
    uniforms: Record<string, { value: unknown }>;
    vertexShader: string;
    fragmentShader: string;
  }) => void;
  customProgramCacheKey?: () => string;
}

/** Create the solid fallback material — the documented degradation path. */
export function createSolidFallbackMaterial(
  THREE: ThreeLike,
  settings: FabricVisualSettings,
  colorOverride?: string,
): unknown {
  return new THREE.MeshStandardMaterial({
    color: colorOverride ?? settings.colorHex,
    roughness: settings.roughness,
    metalness: 0.0,
    side: 2, // DoubleSide — cloth is visible from both faces
  });
}

/** Create the weave-detailed material by injecting the procedural shader
 * into three.js MeshStandardMaterial. Assumes eligibility was checked; the
 * geometry must carry a `uv` attribute in flat-pattern millimetres. */
export function createWeaveMaterial(
  THREE: ThreeLike,
  settings: FabricVisualSettings,
  orientation: WeaveOrientation,
): unknown {
  const material = new THREE.MeshStandardMaterial({
    color: settings.colorHex,
    roughness: settings.roughness,
    metalness: 0.0,
    side: 2,
  }) as InjectableMaterial;

  const warp = normalizeWarpAxis(orientation.warpAxisUv);
  if (!warp) {
    // Defensive: eligibility should have caught this; degrade rather than throw.
    return material;
  }
  const familyIndex = WEAVE_FAMILY_INDEX[settings.family];
  const warpValue = warp;
  const uniforms: Record<string, { value: unknown }> = {};

  material.onBeforeCompile = (shader) => {
    shader.uniforms.uThreadsPerMm = { value: settings.threadsPerMm };
    shader.uniforms.uCrimpStrength = { value: settings.crimpStrength };
    shader.uniforms.uSheenStrength = { value: settings.sheenStrength };
    shader.uniforms.uWarpAxis = { value: { x: warpValue.x, y: warpValue.y } };
    shader.uniforms.uFamily = { value: familyIndex };
    Object.assign(uniforms, shader.uniforms);

    shader.vertexShader = shader.vertexShader
      .replace('#include <common>', `#include <common>
varying vec2 vUvMm;`)
      .replace('#include <uv_vertex>', `#include <uv_vertex>
vUvMm = uv;`);

    shader.fragmentShader = shader.fragmentShader
      .replace('#include <common>', `#include <common>
varying vec2 vUvMm;
${WEAVE_GLSL}`)
      .replace(
        '#include <normal_fragment_begin>',
        `#include <normal_fragment_begin>
{
  // Warp-aligned thread coordinates: x across-warp, y along-warp.
  vec2 warpU = normalize(uWarpAxis);
  vec2 warpV = vec2(-warpU.y, warpU.x);
  vec2 aligned = vec2(dot(vUvMm, warpV), dot(vUvMm, warpU));
  // View-space directions of increasing uv via screen-space derivatives.
  vec3 q0 = dFdx(-vViewPosition);
  vec3 q1 = dFdy(-vViewPosition);
  vec2 st0 = dFdx(aligned);
  vec2 st1 = dFdy(aligned);
  float det = st0.x * st1.y - st1.x * st0.y;
  if (abs(det) > 1e-12) {
    vec3 dirU = normalize(q0 * st1.y - q1 * st0.y);
    vec3 dirV = normalize(q1 * st0.x - q0 * st1.x);
    normal = weavePerturbNormal(normal, dirU, dirV, aligned);
    diffuseColor.rgb = weaveTint(diffuseColor.rgb, aligned);
    // Directional sheen: roughness drops when the view aligns with the
    // warp direction — the satin/twill highlight follows the grain.
    vec3 viewDir = normalize(vViewPosition);
    float warpAlign = abs(dot(viewDir, dirV));
    // Family character: satin's long floats are lustrous, plain matte,
    // twill in between — the aggregate sheen difference is what distinguishes
    // these cloths at garment distance where individual threads cannot
    // resolve, exactly as in real fabric photography.
    float familySheen = uFamily > 1.5 ? 1.8 : (uFamily > 0.5 ? 1.0 : 0.55);
    float sheenDrop = uSheenStrength * familySheen * warpAlign * 0.45;
    roughnessFactor = clamp(roughnessFactor - sheenDrop, 0.08, 1.0);
  }
}`,
      );
  };
  material.customProgramCacheKey = () =>
    `weave-${settings.family}-${settings.threadsPerMm}-${settings.crimpStrength}-${settings.sheenStrength}`;
  return material;
}
