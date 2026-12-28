import { describe, expect, it, vi } from 'vitest';
import type { DrapeWorkRequest } from '../types/generated/DrapeWorkRequest';
import { DrapeWorkerClient, WorkerUnavailableError } from './workerClient';
import type { DrapeWorkerCommand, DrapeWorkerEvent } from './workerProtocol';
import { createFastPreviewExecutor } from './fastExecutor';

/** Fake Worker recording posted commands and allowing scripted events. */
class FakeWorker {
  static instances: FakeWorker[] = [];
  onmessage: ((message: MessageEvent<DrapeWorkerEvent>) => void) | null = null;
  onerror: ((error: ErrorEvent) => void) | null = null;
  posted: DrapeWorkerCommand[] = [];
  terminated = false;
  ready = false;

  constructor() {
    FakeWorker.instances.push(this);
  }

  postMessage(command: DrapeWorkerCommand) {
    this.posted.push(command);
    if (command.type === 'init') {
      // Async like a real wasm initialization.
      queueMicrotask(() => {
        this.ready = true;
        this.onmessage?.({ data: { type: 'ready' } } as MessageEvent<DrapeWorkerEvent>);
      });
    }
  }

  respondBatch(jobId: number, response: unknown) {
    this.onmessage?.({ data: { type: 'batch-done', jobId, response } } as MessageEvent<DrapeWorkerEvent>);
  }

  failBatch(jobId: number, message: string) {
    this.onmessage?.({ data: { type: 'batch-error', jobId, message } } as MessageEvent<DrapeWorkerEvent>);
  }

  terminate() {
    this.terminated = true;
  }
}

vi.stubGlobal('Worker', FakeWorker);

function fakeRequest(): DrapeWorkRequest {
  return { pattern: {}, drape: { solver: { batchSteps: 60 } } } as never;
}

describe('DrapeWorkerClient', () => {
  it('initializes the worker lazily on first execution', async () => {
    FakeWorker.instances = [];
    const client = new DrapeWorkerClient();
    expect(FakeWorker.instances).toHaveLength(0);
    const pending = client.execute(1, fakeRequest());
    expect(FakeWorker.instances).toHaveLength(1);
    const worker = FakeWorker.instances[0];
    await vi.waitFor(() => expect(worker.ready).toBe(true));
    worker.respondBatch(1, { status: 'in-progress' });
    const response = await pending;
    expect(response).toEqual({ status: 'in-progress' });
  });

  it('rejects batch promises when the worker reports an error', async () => {
    const client = new DrapeWorkerClient();
    const pending = client.execute(2, fakeRequest());
    const worker = FakeWorker.instances[FakeWorker.instances.length - 1];
    await vi.waitFor(() => expect(worker.ready).toBe(true));
    worker.failBatch(2, 'kernel panic');
    await expect(pending).rejects.toThrow('kernel panic');
  });

  it('discards responses for unknown or superseded jobs', async () => {
    const client = new DrapeWorkerClient();
    const pending = client.execute(3, fakeRequest());
    const worker = FakeWorker.instances[FakeWorker.instances.length - 1];
    await vi.waitFor(() => expect(worker.ready).toBe(true));
    // A response for a job that was never issued must not resolve anything.
    worker.respondBatch(99, { status: 'equilibrium' });
    worker.respondBatch(3, { status: 'equilibrium' });
    expect(await pending).toEqual({ status: 'equilibrium' });
  });

  it('a mid-job worker crash rejects in-flight batches and resets the client', async () => {
    const client = new DrapeWorkerClient();
    const pending = client.execute(5, fakeRequest());
    const worker = FakeWorker.instances[FakeWorker.instances.length - 1];
    await vi.waitFor(() => expect(worker.ready).toBe(true));
    const before = FakeWorker.instances.length;
    // A crash after initialization must not leave the batch hanging or let
    // later jobs post into the dead worker.
    worker.onerror?.({ message: 'uncaught wasm trap' } as ErrorEvent);
    await expect(pending).rejects.toThrow(WorkerUnavailableError);
    expect(worker.terminated).toBe(true);
    // The next job must initialize a fresh worker rather than reuse the
    // crashed one.
    const retry = client.execute(6, fakeRequest());
    expect(FakeWorker.instances.length).toBe(before + 1);
    const fresh = FakeWorker.instances[FakeWorker.instances.length - 1];
    await vi.waitFor(() => expect(fresh.ready).toBe(true));
    fresh.respondBatch(6, { status: 'equilibrium' });
    expect(await retry).toEqual({ status: 'equilibrium' });
  });

  it('terminating rejects in-flight batches and resets initialization', async () => {
    const client = new DrapeWorkerClient();
    const pending = client.execute(4, fakeRequest());
    await vi.waitFor(() => expect(FakeWorker.instances[FakeWorker.instances.length - 1].ready).toBe(true));
    client.terminate();
    await expect(pending).rejects.toThrow(WorkerUnavailableError);
  });
});

describe('createFastPreviewExecutor', () => {
  it('parses the kernel response and returns the preview', () => {
    const preview = { pieces: [], form: null };
    const executor = createFastPreviewExecutor({
      performPreviewWork: (json) => {
        const request = JSON.parse(json);
        expect(request.pattern).toEqual({ meta: { name: 'x' } });
        return JSON.stringify({ preview });
      },
    });
    const result = executor({
      pattern: { meta: { name: 'x' } } as never,
      evaluation: { units: 'metric', overrides: {}, pointDeltas: {} },
      preview: { gridRows: 2 } as never,
    });
    expect(result).toEqual(preview);
  });

  it('throws when the response carries no preview artifact', () => {
    const executor = createFastPreviewExecutor({
      performPreviewWork: () => JSON.stringify({}),
    });
    expect(() =>
      executor({
        pattern: {} as never,
        evaluation: { units: 'metric', overrides: {}, pointDeltas: {} },
        preview: {} as never,
      }),
    ).toThrow('did not contain a garment preview');
  });

  it('propagates kernel validation failures', () => {
    const executor = createFastPreviewExecutor({
      performPreviewWork: () => {
        throw new Error('validation failed: grid rows out of range');
      },
    });
    expect(() =>
      executor({
        pattern: {} as never,
        evaluation: { units: 'metric', overrides: {}, pointDeltas: {} },
        preview: {} as never,
      }),
    ).toThrow('grid rows out of range');
  });
});
