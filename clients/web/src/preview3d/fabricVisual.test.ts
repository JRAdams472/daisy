import { describe, expect, it } from 'vitest';
import {
  DEFAULT_FABRIC_VISUAL,
  validateFabricVisualSettings,
  visualSettingsAffectKernelRequest,
} from './fabricVisual';
import { normalizeWarpAxis, weaveEligibility, weaveShaderSource, WEAVE_FAMILY_INDEX } from './weaveMaterial';
import { buildAccurateScene } from './meshbuild';
import type { GarmentDrapeArtifact } from '../types/generated/GarmentDrapeArtifact';

describe('validateFabricVisualSettings', () => {
  it('accepts defaults unchanged', () => {
    const result = validateFabricVisualSettings(DEFAULT_FABRIC_VISUAL);
    expect(result.ok).toBe(true);
  });

  it('rejects excessive thread counts (#34 negative case)', () => {
    const result = validateFabricVisualSettings({ threadsPerMm: 500 });
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.problems.join()).toContain('threads per millimetre');
  });

  it('rejects non-finite scale values', () => {
    for (const input of [
      { threadsPerMm: Number.NaN },
      { roughness: -0.5 },
      { sheenStrength: 2 },
      { crimpStrength: Number.POSITIVE_INFINITY },
    ]) {
      expect(validateFabricVisualSettings(input).ok).toBe(false);
    }
  });

  it('rejects unknown weave families and malformed colors', () => {
    expect(validateFabricVisualSettings({ family: 'denim' as never }).ok).toBe(false);
    expect(validateFabricVisualSettings({ colorHex: 'blue' }).ok).toBe(false);
    expect(validateFabricVisualSettings({ colorHex: '#7f9ccb' }).ok).toBe(true);
  });

  it('rejects unbounded edge thickness', () => {
    expect(validateFabricVisualSettings({ edgeThicknessMm: 50 }).ok).toBe(false);
    expect(validateFabricVisualSettings({ edgeThicknessMm: 1.5 }).ok).toBe(true);
  });
});

describe('cache separation (#34)', () => {
  it('visual settings never affect the kernel request by design', () => {
    expect(visualSettingsAffectKernelRequest()).toBe(false);
  });
});

describe('weave eligibility and fallback', () => {
  const settings = DEFAULT_FABRIC_VISUAL;

  it('missing UVs degrade to documented fallback, never a guess', () => {
    const result = weaveEligibility({ uvsMm: null, warpAxisUv: { x: 0, y: 1 }, settings });
    expect(result.eligible).toBe(false);
    if (!result.eligible) expect(result.reason).toContain('UV');
  });

  it('missing or degenerate warp axis degrades to fallback', () => {
    expect(weaveEligibility({ uvsMm: new Float32Array(6), warpAxisUv: null, settings }).eligible).toBe(false);
    expect(
      weaveEligibility({ uvsMm: new Float32Array(6), warpAxisUv: { x: 0, y: 0 }, settings }).eligible,
    ).toBe(false);
    expect(
      weaveEligibility({ uvsMm: new Float32Array(6), warpAxisUv: { x: Number.NaN, y: 1 }, settings }).eligible,
    ).toBe(false);
  });

  it('disabled weave is an explicit fallback reason', () => {
    const result = weaveEligibility({
      uvsMm: new Float32Array(6),
      warpAxisUv: { x: 0, y: 1 },
      settings: { ...settings, weaveEnabled: false },
    });
    expect(result.eligible).toBe(false);
    if (!result.eligible) expect(result.reason).toContain('disabled');
  });

  it('valid orientation is eligible with normalized axis', () => {
    const result = weaveEligibility({
      uvsMm: new Float32Array(6),
      warpAxisUv: { x: 0, y: 2 },
      settings,
    });
    expect(result.eligible).toBe(true);
    if (result.eligible) {
      expect(result.warpAxis.y).toBeCloseTo(1);
      expect(result.warpAxis.x).toBeCloseTo(0);
    }
  });
});

describe('warp axis normalization', () => {
  it('normalizes to unit length', () => {
    const axis = normalizeWarpAxis({ x: 3, y: 4 });
    expect(axis).not.toBeNull();
    expect(Math.hypot(axis!.x, axis!.y)).toBeCloseTo(1);
  });
  it('rejects degenerate input', () => {
    expect(normalizeWarpAxis(null)).toBeNull();
    expect(normalizeWarpAxis({ x: 0, y: 0 })).toBeNull();
  });
});

describe('shader source', () => {
  it('contains the family patterns and no texture lookups', () => {
    const source = weaveShaderSource();
    expect(source).toContain('weaveDominance');
    expect(source).not.toContain('texture2D');
    expect(source).not.toContain('texture(');
    expect(WEAVE_FAMILY_INDEX).toEqual({ plain: 0, twill: 1, satin: 2 });
  });
});

describe('meshbuild UV handling', () => {
  function artifact(overrides?: {
    uvs?: Array<{ x: number; y: number }>;
    warp?: { x: number; y: number };
  }): GarmentDrapeArtifact {
    return {
      artifactVersion: 1,
      canonicalUnits: 'mm',
      instances: [
        {
          instanceId: 'piece-a',
          sourcePieceId: 'piece-a',
          side: 'right',
          mirroredAcrossCentre: false,
          positionsMm: [
            { x: 0, y: 0, z: 0 },
            { x: 100, y: 0, z: 0 },
            { x: 0, y: 100, z: 0 },
          ],
          triangles: [[0, 1, 2]],
          uvsMm: overrides?.uvs ?? [
            { x: 0, y: 0 },
            { x: 100, y: 0 },
            { x: 0, y: 100 },
          ],
          warpAxisUv: overrides?.warp ?? { x: 0, y: 1 },
        },
      ],
    } as GarmentDrapeArtifact;
  }

  it('carries UVs and warp axis through to render data', () => {
    const scene = buildAccurateScene(artifact());
    expect(scene.pieces[0].uvsMm).not.toBeNull();
    expect(scene.pieces[0].uvsMm!.length).toBe(6);
    expect(scene.pieces[0].warpAxisUv).toEqual({ x: 0, y: 1 });
  });

  it('non-finite UV data degrades to null — fallback, not shader garbage', () => {
    const scene = buildAccurateScene(
      artifact({
        uvs: [
          { x: 0, y: 0 },
          { x: Number.NaN, y: 0 },
          { x: 0, y: 100 },
        ],
      }),
    );
    expect(scene.pieces[0].uvsMm).toBeNull();
    expect(scene.pieces[0].warpAxisUv).toBeNull();
  });
});
