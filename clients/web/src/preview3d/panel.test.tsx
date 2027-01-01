import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { DrapeWorkResponse } from '../types/generated/DrapeWorkResponse';
import type { GarmentPreview } from '../types/generated/GarmentPreview';
import { Preview3DController, type Preview3DInputs } from './controller';
import { DEFAULT_CLOTH_OPTIONS, DEFAULT_DRAPE_OPTIONS, DEFAULT_PREVIEW_OPTIONS } from './defaults';
import { Preview3DPanel } from './Preview3DPanel';

// The viewer requires WebGL; the panel contract is about state-driven UI,
// so the viewport is replaced with a minimal stand-in.
vi.mock('./Viewer3D', () => ({
  Viewer3D: () => <div data-testid="viewer3d-host" />,
}));

function makeInputs(): Preview3DInputs {
  return {
    pattern: { meta: { name: 'panel-test' } } as never,
    evaluation: { units: 'metric', overrides: {}, pointDeltas: {} },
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
        instanceId: 'p',
        pieceId: 'p',
        side: 'centre',
        mesh: {
          vertices: [
            { x: 0, y: 0, z: 0 },
            { x: 10, y: 0, z: 0 },
            { x: 0, y: 10, z: 0 },
          ],
          triangles: [[0, 1, 2]],
        },
      },
    ],
    form: null,
  } as never;
}

function fakeResponse(status: 'equilibrium' | 'incomplete-step-limit'): DrapeWorkResponse {
  return {
    status,
    state: {
      stateVersion: 1,
      stepIndex: 662,
      stage: 'finished',
      positionsMm: [],
      velocitiesMmPerS: [],
      equilibriumStreak: 60,
      cacheKey: 'k',
    },
    artifact: {
      instances: [
        {
          instanceId: 'i',
          sourcePieceId: 'p',
          mirroredAcrossCentre: false,
          positionsMm: [
            { x: 0, y: 0, z: 0 },
            { x: 10, y: 0, z: 0 },
            { x: 0, y: 10, z: 0 },
          ],
          velocitiesMmPerS: [],
          triangles: [[0, 1, 2]],
          uvsMm: [],
        },
      ],
    },
    diagnostics: {
      simulatedSeconds: 1.38,
      fabric: { ...DEFAULT_DRAPE_OPTIONS.fabric },
      solver: { ...DEFAULT_DRAPE_OPTIONS.solver },
      finalPenetration: { penetratingVertexCount: 0, maxPenetrationMm: 0 },
      finalStrain: { maxStrain: 0.02, p95Strain: 0.018, maxExcessMm: 0.4, p95ExcessMm: 0.3 },
      finalStitchSeparation: { maxSeparationMm: 1.2, p95SeparationMm: 0.9 },
    },
  } as never;
}

function setup(batchResults?: DrapeWorkResponse[]) {
  const results = batchResults ?? [fakeResponse('equilibrium')];
  const executor = {
    execute: vi.fn(async () => results[Math.min(results.length - 1, 0)]),
  };
  const controller = new Preview3DController(() => fakePreview(), executor);
  const inputs = makeInputs();
  const utils = render(
    <Preview3DPanel controller={controller} pattern={inputs.pattern} evaluation={inputs.evaluation} />,
  );
  return { controller, executor, inputs, ...utils };
}

describe('Preview3DPanel', () => {
  afterEach(() => cleanup());

  it('labels the fast preview as approximate and not fit validation', async () => {
    setup();
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('Approximate geometric preview');
      expect(screen.getByRole('status').textContent).toContain('not a physical fit validation');
    });
  });

  it('states the weave solid-color fallback honestly in fast preview (#34)', async () => {
    setup();
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('Approximate geometric preview');
    });
    // Weave is enabled by default and the fast preview carries no UVs, so
    // the fallback must be declared rather than silently inert.
    expect(screen.getByRole('status').textContent).toContain('solid color');
  });

  it('drops the fast-preview weave note once accurate results carry UVs (#34)', async () => {
    setup();
    fireEvent.click(screen.getByRole('button', { name: 'Run accurate drape' }));
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('Accurate drape complete');
    });
    expect(screen.getByRole('status').textContent ?? '').not.toContain('solid color');
  });

  it('runs the accurate drape on explicit action and shows completion', async () => {
    setup();
    fireEvent.click(screen.getByRole('button', { name: 'Run accurate drape' }));
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('Accurate drape complete');
    });
  });

  it('surfaces the equilibrium diagnostics after completion', async () => {
    setup();
    fireEvent.click(screen.getByRole('button', { name: 'Run accurate drape' }));
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('Accurate drape complete');
    });
    const text = document.body.textContent ?? '';
    expect(text).toContain('Equilibrium reached');
    expect(text).toContain('662 steps');
    expect(text).toContain('0 vertices, max 0.00 mm');
    expect(text).toContain('Self-collision');
    expect(text).toContain('disabled');
  });

  it('marks incomplete results explicitly as not final', async () => {
    setup([fakeResponse('incomplete-step-limit')]);
    fireEvent.click(screen.getByRole('button', { name: 'Run accurate drape' }));
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('did not reach equilibrium');
      expect(screen.getByRole('status').textContent).toContain('not a final result');
    });
  });

  it('offers cancellation while running', async () => {
    let resolveBatch: ((response: DrapeWorkResponse) => void) | null = null;
    const executor = {
      execute: vi.fn(
        () =>
          new Promise<DrapeWorkResponse>((resolve) => {
            resolveBatch = resolve;
          }),
      ),
    };
    const controller = new Preview3DController(() => fakePreview(), executor);
    const inputs = makeInputs();
    render(<Preview3DPanel controller={controller} pattern={inputs.pattern} evaluation={inputs.evaluation} />);
    fireEvent.click(screen.getByRole('button', { name: 'Run accurate drape' }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Cancel' })).toBeDefined();
    });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    resolveBatch!(fakeResponse('equilibrium'));
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('cancelled');
    });
    // Retry is available after cancellation.
    expect(screen.getByRole('button', { name: 'Retry' })).toBeDefined();
  });

  it('toggles dress-form visibility and resets the view', async () => {
    setup();
    const formToggle = screen.getByRole('checkbox', { name: 'Dress form' });
    expect((formToggle as HTMLInputElement).checked).toBe(true);
    fireEvent.click(formToggle);
    expect((formToggle as HTMLInputElement).checked).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'Reset view' }));
  });

  it('announces progress through a live region and progress bar while running', async () => {
    let resolveBatch: ((response: DrapeWorkResponse) => void) | null = null;
    const executor = {
      execute: vi.fn(
        () =>
          new Promise<DrapeWorkResponse>((resolve) => {
            resolveBatch = resolve;
          }),
      ),
    };
    const controller = new Preview3DController(() => fakePreview(), executor);
    const inputs = makeInputs();
    render(<Preview3DPanel controller={controller} pattern={inputs.pattern} evaluation={inputs.evaluation} />);
    fireEvent.click(screen.getByRole('button', { name: 'Run accurate drape' }));
    resolveBatch!({
      ...fakeResponse('equilibrium'),
      status: 'in-progress',
    } as never);
    await waitFor(() => {
      expect(screen.getByRole('progressbar')).toBeDefined();
      expect(screen.getByRole('status').textContent).toContain('in progress');
    });
  });

  it('enables self-collision with the validated in-envelope thickness in the accurate request (#65)', async () => {
    const requests: unknown[] = [];
    const executor = {
      execute: vi.fn(async (_jobId: number, request: unknown) => {
        requests.push(request);
        return fakeResponse('equilibrium');
      }),
    };
    const controller = new Preview3DController(() => fakePreview(), executor);
    const inputs = makeInputs();
    render(<Preview3DPanel controller={controller} pattern={inputs.pattern} evaluation={inputs.evaluation} />);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Self-collision' }));
    fireEvent.click(screen.getByRole('button', { name: 'Run accurate drape' }));
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('Accurate drape complete');
    });
    expect(requests.length).toBeGreaterThan(0);
    const fabric = (requests[0] as { drape: { fabric: { selfCollision: boolean; contactThicknessMm: number } } })
      .drape.fabric;
    expect(fabric.selfCollision).toBe(true);
    expect(fabric.contactThicknessMm).toBe(1.0);
  });

  it('states the thickness-envelope caveat when self-collision is enabled (#65)', async () => {
    setup();
    expect(document.body.textContent ?? '').not.toContain('viable envelope');
    fireEvent.click(screen.getByRole('checkbox', { name: 'Self-collision' }));
    await waitFor(() => {
      expect(document.body.textContent ?? '').toContain('viable envelope');
      expect(document.body.textContent ?? '').toContain('1 mm contact thickness');
    });
  });

  it('leaves self-collision disabled at the legacy scalar default when untouched (#65)', async () => {
    const requests: unknown[] = [];
    const executor = {
      execute: vi.fn(async (_jobId: number, request: unknown) => {
        requests.push(request);
        return fakeResponse('equilibrium');
      }),
    };
    const controller = new Preview3DController(() => fakePreview(), executor);
    const inputs = makeInputs();
    render(<Preview3DPanel controller={controller} pattern={inputs.pattern} evaluation={inputs.evaluation} />);
    fireEvent.click(screen.getByRole('button', { name: 'Run accurate drape' }));
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('Accurate drape complete');
    });
    const fabric = (requests[0] as { drape: { fabric: { selfCollision: boolean; contactThicknessMm: number } } })
      .drape.fabric;
    expect(fabric.selfCollision).toBe(false);
    expect(fabric.contactThicknessMm).toBe(2.0);
  });

  it('displays activation and crossing diagnostics from the self-collision report (#65)', async () => {
    const response = fakeResponse('equilibrium') as unknown as {
      diagnostics: {
        fabric: { selfCollision: boolean };
        selfCollisionReport: unknown;
      };
    };
    response.diagnostics.fabric.selfCollision = true;
    response.diagnostics.selfCollisionReport = {
      activated: true,
      activationStep: 544,
      initialCrossingPairs: 3,
      repairIterations: 12,
      residualCrossingPairs: 0,
      finalCrossingPairs: 0,
      proximityInitialPairs: 90,
      proximityIterations: 40,
      proximityResidualPairs: 0,
      proximityMaxDeficitMm: 4.25,
    };
    setup([response as never]);
    fireEvent.click(screen.getByRole('button', { name: 'Run accurate drape' }));
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('Accurate drape complete');
    });
    const text = document.body.textContent ?? '';
    expect(text).toContain('step 544');
    expect(text).toContain('3 at activation, 0 after repair, 0 in the final mesh');
    expect(text).toContain('90 overlapping pairs unwound');
  });

  it('shows kernel errors in the fast preview state', async () => {
    const controller = new Preview3DController(
      () => {
        throw new Error('pattern evaluation failed');
      },
      { execute: vi.fn() },
    );
    const inputs = makeInputs();
    render(<Preview3DPanel controller={controller} pattern={inputs.pattern} evaluation={inputs.evaluation} />);
    await waitFor(() => {
      expect(screen.getByRole('status').textContent).toContain('Fast preview unavailable');
      expect(screen.getByRole('status').textContent).toContain('pattern evaluation failed');
    });
  });
});
