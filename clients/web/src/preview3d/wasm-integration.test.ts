import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import { initSync, performDrapeWork, performPreviewWork } from '../kernel-wasm/pattern_kernel';
import type { DrapeWorkRequest } from '../types/generated/DrapeWorkRequest';
import type { DrapeWorkResponse } from '../types/generated/DrapeWorkResponse';
import type { GarmentPreview } from '../types/generated/GarmentPreview';
import type { PatternDefinition } from '../types/generated/PatternDefinition';
import { DEFAULT_CLOTH_OPTIONS, DEFAULT_DRAPE_OPTIONS, DEFAULT_PREVIEW_OPTIONS } from './defaults';
import { buildAccurateScene, buildFastScene } from './meshbuild';

function readJson(path: string) {
  return JSON.parse(readFileSync(path, 'utf8'));
}

function loadSkirt(): { pattern: PatternDefinition; overrides: Record<string, number> } {
  const pattern = readJson('../../data/patterns/skirt.json') as PatternDefinition;
  const overrides = Object.fromEntries(
    Object.entries(pattern.parameters)
      .filter(([, parameter]) => (parameter as { kind: string; defaultMm?: number }).kind === 'body')
      .map(([key, parameter]) => [key, (parameter as { defaultMm: number }).defaultMm]),
  );
  return { pattern, overrides };
}

describe('preview3d wasm kernel boundary', () => {
  beforeAll(() => {
    const bytes = readFileSync('src/kernel-wasm/pattern_kernel_bg.wasm');
    initSync({ module: bytes });
  });

  it('generates a fast preview whose meshes convert to render data', () => {
    const { pattern, overrides } = loadSkirt();
    const request = {
      pattern,
      evaluation: { units: 'metric', overrides, pointDeltas: {} },
      preview: { ...DEFAULT_PREVIEW_OPTIONS },
    };
    const response = JSON.parse(performPreviewWork(JSON.stringify(request))) as { preview: GarmentPreview };
    expect(response.preview.pieces.length).toBeGreaterThan(0);
    const scene = buildFastScene(response.preview);
    expect(scene.pieces.length).toBeGreaterThan(0);
    expect(scene.form).not.toBeNull();
    for (const piece of scene.pieces) {
      expect(piece.positions.length).toBeGreaterThan(0);
      expect(piece.indices.length % 3).toBe(0);
      for (const value of piece.positions) {
        expect(Number.isFinite(value)).toBe(true);
      }
    }
  });

  it('advances one accurate drape batch and resumes from returned state', () => {
    const { pattern, overrides } = loadSkirt();
    const base: DrapeWorkRequest = {
      pattern,
      evaluation: { units: 'metric', overrides, pointDeltas: {} },
      cloth: { ...DEFAULT_CLOTH_OPTIONS },
      drape: {
        fabric: { ...DEFAULT_DRAPE_OPTIONS.fabric },
        solver: { ...DEFAULT_DRAPE_OPTIONS.solver, batchSteps: 20 },
      },
    } as DrapeWorkRequest;

    const first = JSON.parse(performDrapeWork(JSON.stringify(base))) as DrapeWorkResponse;
    expect(first.status).toBe('in-progress');
    expect(first.state.stepIndex).toBe(20);
    expect(first.state.cacheKey.length).toBeGreaterThan(0);

    const second = JSON.parse(
      performDrapeWork(JSON.stringify({ ...base, resume: first.state })),
    ) as DrapeWorkResponse;
    expect(second.state.stepIndex).toBe(40);
    // Resume chain is accepted only for the identical cache key.
    expect(second.state.cacheKey).toBe(first.state.cacheKey);

    // Accurate artifact meshes convert to render data at every stage.
    const scene = buildAccurateScene(second.artifact);
    expect(scene.pieces.length).toBeGreaterThan(0);
  }, 60_000);

  it('rejects a resume state whose cache key does not match the request', () => {
    const { pattern, overrides } = loadSkirt();
    const base: DrapeWorkRequest = {
      pattern,
      evaluation: { units: 'metric', overrides, pointDeltas: {} },
      cloth: { ...DEFAULT_CLOTH_OPTIONS },
      drape: {
        fabric: { ...DEFAULT_DRAPE_OPTIONS.fabric },
        solver: { ...DEFAULT_DRAPE_OPTIONS.solver, batchSteps: 20 },
      },
    } as DrapeWorkRequest;
    const first = JSON.parse(performDrapeWork(JSON.stringify(base))) as DrapeWorkResponse;

    // Tamper with the solver settings: the cache key must now mismatch.
    const tampered = {
      ...base,
      drape: {
        fabric: { ...base.drape.fabric },
        solver: { ...base.drape.solver, iterations: 16 },
      },
      resume: first.state,
    };
    expect(() => performDrapeWork(JSON.stringify(tampered))).toThrow();
  }, 60_000);
});
