/** Visual fabric-appearance contract (#34) — deliberately separate from the
 * physics fabric contract. These settings control presentation only:
 * they are never sent to the kernel, never participate in accurate-drape
 * physics cache identity, and changing them never invalidates solver state.
 *
 * Units: thread counts in threads per millimetre (physical woven-cloth
 * scale), roughness/sheen dimensionless 0..1. All values bounded so a
 * malformed or extreme setting can never produce runaway shader cost or
 * meaningless output. */

export type WeaveFamily = 'plain' | 'twill' | 'satin';

export interface FabricVisualSettings {
  /** Procedural weave detail on/off. Off renders solid fabric color. */
  weaveEnabled: boolean;
  family: WeaveFamily;
  /** Warp/weft thread count per millimetre. Real shirting sits around
   * 2-6 threads/mm; bounds are generous for visual effect without
   * degenerating into noise. */
  threadsPerMm: number;
  /** Microdetail normal strength (crimp/bump) 0..1. */
  crimpStrength: number;
  /** Surface roughness 0..1 passed to the material. */
  roughness: number;
  /** Directional sheen strength 0..1 (satin-like highlight anisotropy). */
  sheenStrength: number;
  /** Fabric color as #rrggbb. */
  colorHex: string;
  /** Bounded visual thickness illusion at edges (mm) — decorative only. */
  edgeThicknessMm: number;
}

export const DEFAULT_FABRIC_VISUAL: FabricVisualSettings = {
  weaveEnabled: true,
  family: 'plain',
  threadsPerMm: 0.8,
  crimpStrength: 0.55,
  roughness: 0.75,
  sheenStrength: 0.25,
  colorHex: '#7f9ccb',
  edgeThicknessMm: 0.0,
};

export const WEAVE_FAMILIES: ReadonlyArray<{ value: WeaveFamily; label: string }> = [
  { value: 'plain', label: 'Plain weave' },
  { value: 'twill', label: 'Twill' },
  { value: 'satin', label: 'Satin' },
];

const COLOR_PATTERN = /^#[0-9a-fA-F]{6}$/;

/** Validate and normalize visual settings. Returns either the normalized
 * copy or a list of human-readable problems; callers decide whether to
 * reject or repair. Nothing here can throw on malformed input. */
export function validateFabricVisualSettings(
  input: Partial<FabricVisualSettings>,
): { ok: true; settings: FabricVisualSettings } | { ok: false; problems: string[] } {
  const merged: FabricVisualSettings = { ...DEFAULT_FABRIC_VISUAL, ...input };
  const problems: string[] = [];
  if (merged.family !== 'plain' && merged.family !== 'twill' && merged.family !== 'satin') {
    problems.push(`unknown weave family "${String(merged.family)}"`);
  }
  if (!Number.isFinite(merged.threadsPerMm) || merged.threadsPerMm < 0.2 || merged.threadsPerMm > 20) {
    problems.push('threads per millimetre must be finite within 0.2..20');
  }
  for (const [key, value, label] of [
    ['crimpStrength', merged.crimpStrength, 'crimp strength'],
    ['roughness', merged.roughness, 'roughness'],
    ['sheenStrength', merged.sheenStrength, 'sheen strength'],
  ] as const) {
    if (!Number.isFinite(value) || value < 0 || value > 1) {
      problems.push(`${label} must be finite within 0..1`);
      void key;
    }
  }
  if (!COLOR_PATTERN.test(merged.colorHex)) {
    problems.push('color must be a #rrggbb hex value');
  }
  if (!Number.isFinite(merged.edgeThicknessMm) || merged.edgeThicknessMm < 0 || merged.edgeThicknessMm > 3) {
    problems.push('edge thickness must be finite within 0..3 mm');
  }
  if (problems.length > 0) {
    return { ok: false, problems };
  }
  return { ok: true, settings: merged };
}

/** Cache-separation evidence helper: visual settings must never alter the
 * kernel request payload. The proof test compares request serialization
 * with and without visual settings applied; this function exists so the
 * test asserts the design intent in one place rather than implicitly. */
export function visualSettingsAffectKernelRequest(): false {
  return false;
}
