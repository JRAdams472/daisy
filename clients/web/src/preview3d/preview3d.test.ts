import { describe, expect, it, vi } from 'vitest';
import type { DrapeWorkRequest } from '../types/generated/DrapeWorkRequest';
import type { DrapeWorkResponse } from '../types/generated/DrapeWorkResponse';
import type { GarmentPreview } from '../types/generated/GarmentPreview';
import { AccurateResultCache } from './cache';
import { Preview3DController, type Preview3DInputs } from './controller';
import { DEFAULT_CLOTH_OPTIONS, DEFAULT_DRAPE_OPTIONS, DEFAULT_PREVIEW_OPTIONS } from './defaults';
import { accurateCacheKey, canonicalJson, fastPreviewKey, fnv1aHex } from './keys';
import { buildAccurateScene, buildFastScene, MeshPayloadError } from './meshbuild';

function fakePattern(name = 'test-pattern') {
  return {
    meta: { name, version: 1 },
    parameters: {},
    points: {},
  } as unknown as Preview3DInputs['pattern'];
}

function makeInputs(name = 'test-pattern'): Preview3DInputs {
  return {
    pattern: fakePattern(name),
    evaluation: { units: 'metric', overrides: { chest: 920 }, pointDeltas: {} },
    preview: { ...DEFAULT_PREVIEW_OPTIONS },
    cloth: { ...DEFAULT_CLOTH_OPTIONS },
    drape: {
      fabric: { ...DEFAULT_DRAPE_OPTIONS.fabric },
      solver: { ...DEFAULT_DRAPE_OPTIONS.solver },
    },
  };
}

function fakePreview(): GarmentPreview {
  return {
    pieces: [
      {
        instanceId: 'piece-a',
        pieceId: 'piece-a',
        side: 'centre',
        mesh: {
          vertices: [
            { x: 0, y: 0, z: 0 },
            { x: 100, y: 0, z: 0 },
            { x: 0, y: 100, z: 0 },
          ],
          triangles: [[0, 1, 2]],
        },
      },
    ],
    form: {
      vertices: [
        { x: 0, y: 0, z: 0 },
        { x: 50, y: 0, z: 50 },
        { x: 0, y: 50, z: 100 },
      ],
      triangles: [[0, 1, 2]],
    },
  } as unknown as GarmentPreview;
}

function fakeResponse(status: 'in-progress' | 'equilibrium' | 'incomplete-step-limit' | 'failed', stepIndex: number): DrapeWorkResponse {
  return {
    status,
    state: {
      stateVersion: 1,
      stepIndex,
      stage: stepIndex < 240 ? 'stitching' : 'settle',
      positionsMm: [],
      velocitiesMmPerS: [],
      equilibriumStreak: 0,
      cacheKey: 'test',
    },
    artifact: {
      instances: [
        {
          instanceId: 'inst-a',
          sourcePieceId: 'piece-a',
          mirroredAcrossCentre: false,
          positionsMm: [
            { x: 0, y: 0, z: 0 },
            { x: 100, y: 0, z: 0 },
            { x: 0, y: 100, z: 0 },
          ],
          velocitiesMmPerS: [],
          triangles: [[0, 1, 2]],
          uvsMm: [],
        },
      ],
    },
    diagnostics: {
      simulatedSeconds: stepIndex / 480,
      fabric: { ...DEFAULT_DRAPE_OPTIONS.fabric },
      solver: { ...DEFAULT_DRAPE_OPTIONS.solver },
      finalPenetration: { penetratingVertexCount: 0, maxPenetrationMm: 0 },
      finalStrain: { maxStrain: 0.01, p95Strain: 0.008, maxExcessMm: 0.2, p95ExcessMm: 0.1 },
      finalStitchSeparation: { maxSeparationMm: 1, p95SeparationMm: 0.5 },
    },
  } as unknown as DrapeWorkResponse;
}

function fakeRequest(inputs: Preview3DInputs): DrapeWorkRequest {
  return {
    pattern: inputs.pattern,
    evaluation: inputs.evaluation,
    cloth: inputs.cloth,
    drape: inputs.drape,
  } as DrapeWorkRequest;
}

describe('canonicalJson / cache keys', () => {
  it('serializes objects deterministically regardless of key insertion order', () => {
    const a = canonicalJson({ b: 1, a: { d: 2, c: 3 } });
    const b = canonicalJson({ a: { c: 3, d: 2 }, b: 1 });
    expect(a).toBe(b);
  });

  it('produces stable fnv1a hashes', () => {
    expect(fnv1aHex('daisy')).toBe(fnv1aHex('daisy'));
    expect(fnv1aHex('daisy')).not.toBe(fnv1aHex('daisy-2'));
  });

  it('accurate key changes when any contract input changes', () => {
    const base = makeInputs();
    const identity = {
      pattern: base.pattern,
      evaluation: base.evaluation,
      cloth: base.cloth,
      drape: base.drape,
    };
    const baseKey = accurateCacheKey(identity);

    const patternChanged = accurateCacheKey({ ...identity, pattern: fakePattern('other') });
    expect(patternChanged).not.toBe(baseKey);

    const evaluationChanged = accurateCacheKey({
      ...identity,
      evaluation: { ...identity.evaluation, overrides: { chest: 921 } },
    });
    expect(evaluationChanged).not.toBe(baseKey);

    const clothChanged = accurateCacheKey({
      ...identity,
      cloth: { ...identity.cloth, targetEdgeLengthMm: 20 },
    });
    expect(clothChanged).not.toBe(baseKey);

    const solverChanged = accurateCacheKey({
      ...identity,
      drape: {
        fabric: { ...identity.drape.fabric },
        solver: { ...identity.drape.solver, iterations: 16 },
      },
    });
    expect(solverChanged).not.toBe(baseKey);

    const fabricChanged = accurateCacheKey({
      ...identity,
      drape: {
        fabric: { ...identity.drape.fabric, surfaceDensityGsm: 300 },
        solver: { ...identity.drape.solver },
      },
    });
    expect(fabricChanged).not.toBe(baseKey);

    // Same content, different construction order: keys must match.
    const reordered = accurateCacheKey({
      pattern: identity.pattern,
      evaluation: { pointDeltas: {}, overrides: { chest: 920 }, units: 'metric' },
      cloth: { ...identity.cloth },
      drape: identity.drape,
    });
    expect(reordered).toBe(baseKey);
  });

  it('fast key is independent of cloth/drape inputs', () => {
    const inputs = makeInputs();
    const fastA = fastPreviewKey({ pattern: inputs.pattern, evaluation: inputs.evaluation, preview: inputs.preview });
    const fastB = fastPreviewKey({ pattern: inputs.pattern, evaluation: inputs.evaluation, preview: inputs.preview });
    expect(fastA).toBe(fastB);
    const fastChanged = fastPreviewKey({
      pattern: fakePattern('other'),
      evaluation: inputs.evaluation,
      preview: inputs.preview,
    });
    expect(fastChanged).not.toBe(fastA);
  });
});

describe('AccurateResultCache', () => {
  it('stores and retrieves results by key', () => {
    const cache = new AccurateResultCache();
    const response = fakeResponse('equilibrium', 800);
    cache.put('key-a', 'canonical-a', response);
    expect(cache.get('key-a', 'canonical-a')?.response).toBe(response);
    expect(cache.size).toBe(1);
  });

  it('evicts least-recently-used entries beyond the entry cap', () => {
    const cache = new AccurateResultCache(2, 1024 * 1024 * 1024);
    cache.put('a', 'ca', fakeResponse('equilibrium', 1));
    cache.put('b', 'cb', fakeResponse('equilibrium', 2));
    cache.get('a', 'ca'); // refresh a so b becomes oldest
    cache.put('c', 'cc', fakeResponse('equilibrium', 3));
    expect(cache.has('a')).toBe(true);
    expect(cache.has('b')).toBe(false);
    expect(cache.has('c')).toBe(true);
  });

  it('evicts entries when the byte budget is exceeded', () => {
    // Tiny byte budget forces eviction even within the entry cap.
    const cache = new AccurateResultCache(10, 10);
    cache.put('a', 'ca', fakeResponse('equilibrium', 1));
    expect(cache.size).toBe(0);
  });

  it('never serves geometry when the canonical input differs under a colliding key', () => {
    const cache = new AccurateResultCache();
    cache.put('key-a', 'canonical-a', fakeResponse('equilibrium', 1));
    // A 32-bit hash collision would present the same key with different
    // inputs; the hit must degrade to a miss rather than serving geometry
    // built from different inputs.
    expect(cache.get('key-a', 'canonical-b')).toBeUndefined();
    expect(cache.get('key-a', 'canonical-a')).toBeDefined();
  });

  it('replacing a key does not double-count bytes', () => {
    const cache = new AccurateResultCache();
    cache.put('a', 'ca', fakeResponse('equilibrium', 1));
    const firstBytes = cache.bytes;
    cache.put('a', 'ca', fakeResponse('equilibrium', 2));
    expect(cache.bytes).toBe(firstBytes);
    expect(cache.size).toBe(1);
  });
});

describe('jobDriver through the controller', () => {
  function makeController() {
    const fastExecutor = vi.fn(() => fakePreview());
    const batches: DrapeWorkRequest[] = [];
    let step = 0;
    const batchExecutor = {
      execute: vi.fn(async (_jobId: number, request: DrapeWorkRequest) => {
        batches.push(request);
        step += 60;
        if (step >= 120) {
          return fakeResponse('equilibrium', step);
        }
        return fakeResponse('in-progress', step);
      }),
    };
    const controller = new Preview3DController(fastExecutor, batchExecutor);
    return { controller, fastExecutor, batchExecutor, batches };
  }

  it('drives batches with resume state until equilibrium', async () => {
    const { controller, batchExecutor, batches } = makeController();
    controller.setInputs(makeInputs());
    controller.startAccurate();
    expect(controller.snapshot().accurate.kind).toBe('running');
    await vi.waitFor(() => {
      expect(controller.snapshot().accurate.kind).toBe('complete');
    });
    // Two batches: first without resume, second with resume state.
    expect(batches).toHaveLength(2);
    expect(batches[0].resume ?? null).toBeNull();
    expect(batches[1].resume).toBeDefined();
    // The batchSteps of the request inputs pass through unmodified so the
    // effective solver inputs match cache identity exactly.
    expect(batches[0].drape.solver.batchSteps).toBe(DEFAULT_DRAPE_OPTIONS.solver.batchSteps);
    expect(batchExecutor.execute).toHaveBeenCalledTimes(2);
  });

  it('caches equilibrium results and serves repeat runs from cache', async () => {
    const { controller, batchExecutor } = makeController();
    controller.setInputs(makeInputs());
    controller.startAccurate();
    await vi.waitFor(() => expect(controller.snapshot().accurate.kind).toBe('complete'));
    expect(batchExecutor.execute).toHaveBeenCalledTimes(2);

    controller.resetAccurate();
    controller.startAccurate();
    const accurate = controller.snapshot().accurate;
    expect(accurate.kind).toBe('complete');
    if (accurate.kind === 'complete') expect(accurate.cacheHit).toBe(true);
    // No new solver work.
    expect(batchExecutor.execute).toHaveBeenCalledTimes(2);
  });

  it('does not cache incomplete results', async () => {
    const batchExecutor = {
      execute: vi.fn(async () => fakeResponse('incomplete-step-limit', 2400)),
    };
    const controller = new Preview3DController(() => fakePreview(), batchExecutor);
    controller.setInputs(makeInputs());
    controller.startAccurate();
    await vi.waitFor(() => expect(controller.snapshot().accurate.kind).toBe('incomplete'));
    expect(controller.cache.size).toBe(0);
  });

  it('surfaces solver failure as a failed state with a reason', async () => {
    const batchExecutor = {
      execute: vi.fn(async () => {
        throw new Error('kernel validation failed: degenerate mesh');
      }),
    };
    const controller = new Preview3DController(() => fakePreview(), batchExecutor);
    controller.setInputs(makeInputs());
    controller.startAccurate();
    await vi.waitFor(() => expect(controller.snapshot().accurate.kind).toBe('failed'));
    const accurate = controller.snapshot().accurate;
    if (accurate.kind === 'failed') expect(accurate.reason).toContain('degenerate mesh');
  });

  it('cancellation stops the job and never caches partial work', async () => {
    let resolveBatch: ((response: DrapeWorkResponse) => void) | null = null;
    const batchExecutor = {
      execute: vi.fn(
        () =>
          new Promise<DrapeWorkResponse>((resolve) => {
            resolveBatch = resolve;
          }),
      ),
    };
    const controller = new Preview3DController(() => fakePreview(), batchExecutor);
    controller.setInputs(makeInputs());
    controller.startAccurate();
    controller.cancelAccurate();
    // Resolve the in-flight batch late: the driver must still terminate as cancelled.
    resolveBatch!(fakeResponse('in-progress', 60));
    await vi.waitFor(() => expect(controller.snapshot().accurate.kind).toBe('cancelled'));
    expect(controller.cache.size).toBe(0);
  });

  it('input changes discard a running job and stale responses never apply', async () => {
    let resolveBatch: ((response: DrapeWorkResponse) => void) | null = null;
    const batchExecutor = {
      execute: vi.fn(
        () =>
          new Promise<DrapeWorkResponse>((resolve) => {
            resolveBatch = resolve;
          }),
      ),
    };
    const controller = new Preview3DController(() => fakePreview(), batchExecutor);
    controller.setInputs(makeInputs());
    controller.startAccurate();
    expect(controller.snapshot().accurate.kind).toBe('running');

    // Change inputs mid-run: the job belongs to the old identity.
    controller.setInputs(makeInputs('edited-pattern'));
    expect(controller.snapshot().accurate.kind).toBe('idle');

    // Late resolution must not leak stale results into the new state.
    resolveBatch!(fakeResponse('equilibrium', 120));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(controller.snapshot().accurate.kind).toBe('idle');
  });


  it('reports an explicit unavailable state when workers are unsupported', () => {
    const controller = new Preview3DController(
      () => fakePreview(),
      { execute: vi.fn() },
      undefined,
      { workers: false },
    );
    controller.setInputs(makeInputs());
    controller.startAccurate();
    const accurate = controller.snapshot().accurate;
    expect(accurate.kind).toBe('unavailable');
  });

  it('accurate key in the snapshot matches the exact solver inputs', () => {
    const { controller } = makeController();
    const inputs = makeInputs();
    controller.setInputs(inputs);
    const expected = accurateCacheKey({
      pattern: inputs.pattern,
      evaluation: inputs.evaluation,
      cloth: inputs.cloth,
      drape: inputs.drape,
    });
    expect(controller.snapshot().accurateKey).toBe(expected);
  });

  it('fast preview reflects input changes and reports kernel errors', () => {
    const failing = new Preview3DController(
      () => {
        throw new Error('pattern invalid');
      },
      { execute: vi.fn() },
    );
    failing.setInputs(makeInputs());
    failing.refreshFastPreview();
    const fast = failing.snapshot().fast;
    expect(fast.kind).toBe('error');
    if (fast.kind === 'error') expect(fast.message).toContain('pattern invalid');

    const working = new Preview3DController(() => fakePreview(), { execute: vi.fn() });
    working.setInputs(makeInputs());
    working.refreshFastPreview();
    expect(working.snapshot().fast.kind).toBe('ready');
  });
});

describe('meshbuild', () => {
  it('converts kernel coordinates to y-up view coordinates', () => {
    const scene = buildFastScene(fakePreview());
    expect(scene.pieces).toHaveLength(1);
    const positions = scene.pieces[0].positions;
    // kernel (x=100, y=0, z=0) -> view (100, 0, 0)
    expect(positions[3]).toBeCloseTo(100);
    // kernel z becomes view y: vertex 2 has z=0... use vertex with z: form check below
    const formPositions = scene.form!.positions;
    // form vertex 2: kernel (0, 50, 100) -> view (0, 100, -50)
    expect(formPositions[6]).toBeCloseTo(0);
    expect(formPositions[7]).toBeCloseTo(100);
    expect(formPositions[8]).toBeCloseTo(-50);
  });

  it('computes unit normals for flat geometry', () => {
    const scene = buildFastScene(fakePreview());
    const normals = scene.pieces[0].normals;
    const length = Math.hypot(normals[0], normals[1], normals[2]);
    expect(length).toBeCloseTo(1);
  });

  it('rejects non-finite positions', () => {
    const bad = fakePreview();
    bad.pieces[0].mesh.vertices[0] = { x: Number.NaN, y: 0, z: 0 };
    expect(() => buildFastScene(bad)).toThrow(MeshPayloadError);
  });

  it('rejects out-of-range triangle indices', () => {
    const bad = fakePreview();
    bad.pieces[0].mesh.triangles = [[0, 1, 99]];
    expect(() => buildFastScene(bad)).toThrow(MeshPayloadError);
  });

  it('rejects implausibly large coordinates', () => {
    const bad = fakePreview();
    bad.pieces[0].mesh.vertices[1] = { x: 2_000_000, y: 0, z: 0 };
    expect(() => buildFastScene(bad)).toThrow(MeshPayloadError);
  });

  it('reverses winding for mirrored instances in accurate scenes', () => {
    const artifact = fakeResponse('equilibrium', 800).artifact;
    artifact.instances[0].mirroredAcrossCentre = true;
    const scene = buildAccurateScene(artifact);
    expect(scene.pieces[0].indices[0]).toBe(0);
    expect(scene.pieces[0].indices[1]).toBe(2);
    expect(scene.pieces[0].indices[2]).toBe(1);
  });

  it('keeps winding for non-mirrored accurate instances', () => {
    const artifact = fakeResponse('equilibrium', 800).artifact;
    const scene = buildAccurateScene(artifact);
    expect(scene.pieces[0].indices[0]).toBe(0);
    expect(scene.pieces[0].indices[1]).toBe(1);
    expect(scene.pieces[0].indices[2]).toBe(2);
  });

  it('rejects malformed accurate payloads', () => {
    expect(() => buildAccurateScene({} as never)).toThrow(MeshPayloadError);
    expect(() => buildFastScene({} as never)).toThrow(MeshPayloadError);
  });
});
