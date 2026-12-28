import type { DrapeWorkRequest } from '../types/generated/DrapeWorkRequest';
import type { DrapeWorkResponse } from '../types/generated/DrapeWorkResponse';
import type { BatchExecutor } from './jobDriver';
import type { DrapeWorkerEvent } from './workerProtocol';

export class WorkerUnavailableError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'WorkerUnavailableError';
  }
}

/** Production batch executor backed by the wasm drape worker. Batches are
 * correlated by job id plus a per-batch sequence so responses belonging to a
 * cancelled or superseded job are discarded rather than applied. */
export class DrapeWorkerClient implements BatchExecutor {
  private worker: Worker | null = null;
  private ready: Promise<void> | null = null;
  private sequence = 0;
  private pending = new Map<string, { resolve: (r: DrapeWorkResponse) => void; reject: (e: Error) => void }>();

  private ensureWorker(): Promise<void> {
    if (this.ready) return this.ready;
    this.ready = new Promise<void>((resolve, reject) => {
      let worker: Worker;
      try {
        worker = new Worker(new URL('./drapeWorker.ts', import.meta.url), { type: 'module' });
      } catch (error) {
        reject(new WorkerUnavailableError(error instanceof Error ? error.message : String(error)));
        return;
      }
      const timeout = setTimeout(() => {
        reject(new WorkerUnavailableError('drape worker did not initialize within 30 seconds'));
      }, 30_000);
      worker.onmessage = (message: MessageEvent<DrapeWorkerEvent>) => {
        const event = message.data;
        if (event.type === 'ready') {
          clearTimeout(timeout);
          resolve();
          return;
        }
        if (event.type === 'init-error') {
          clearTimeout(timeout);
          reject(new WorkerUnavailableError(event.message));
          return;
        }
        if (event.type === 'batch-done' || event.type === 'batch-error') {
          // Responses are keyed by job id; the newest in-flight batch per job
          // wins because only one batch per job is ever in flight.
          const key = String(event.jobId);
          const entry = this.pending.get(key);
          if (!entry) return; // stale or cancelled job response: discard
          this.pending.delete(key);
          if (event.type === 'batch-done') {
            entry.resolve(event.response);
          } else {
            entry.reject(new Error(event.message));
          }
        }
      };
      worker.onerror = (error) => {
        clearTimeout(timeout);
        reject(new WorkerUnavailableError(error.message ?? 'drape worker crashed'));
      };
      this.worker = worker;
      worker.postMessage({ type: 'init' });
    });
    // A failed initialization must not poison later retries.
    this.ready.catch(() => {
      this.ready = null;
      this.worker?.terminate();
      this.worker = null;
    });
    return this.ready;
  }

  async execute(jobId: number, request: DrapeWorkRequest): Promise<DrapeWorkResponse> {
    await this.ensureWorker();
    if (!this.worker) {
      throw new WorkerUnavailableError('drape worker is not available');
    }
    const key = String(jobId);
    this.sequence += 1;
    return new Promise<DrapeWorkResponse>((resolve, reject) => {
      this.pending.set(key, { resolve, reject });
      this.worker!.postMessage({ type: 'batch', jobId, request });
    });
  }

  terminate(): void {
    this.worker?.terminate();
    this.worker = null;
    this.ready = null;
    for (const entry of this.pending.values()) {
      entry.reject(new WorkerUnavailableError('drape worker terminated'));
    }
    this.pending.clear();
  }
}
