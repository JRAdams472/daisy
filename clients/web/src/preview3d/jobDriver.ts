import type { DrapeWorkRequest } from '../types/generated/DrapeWorkRequest';
import type { DrapeWorkResponse } from '../types/generated/DrapeWorkResponse';
import type { DrapeJobState } from '../types/generated/DrapeJobState';

/** Abstraction over batch execution so the controller logic can be tested
 * without a real web worker: production uses the wasm worker driver, tests
 * use a synchronous fake. */
export interface BatchExecutor {
  execute(jobId: number, request: DrapeWorkRequest): Promise<DrapeWorkResponse>;
}

export interface JobProgress {
  jobId: number;
  stepIndex: number;
  maxTotalSteps: number;
  stage: string;
  batchCount: number;
}

export type JobTerminal =
  | { kind: 'equilibrium'; response: DrapeWorkResponse; batches: number; elapsedMs: number }
  | { kind: 'incomplete'; response: DrapeWorkResponse; batches: number; elapsedMs: number }
  | { kind: 'failed'; response: DrapeWorkResponse | null; reason: string; batches: number; elapsedMs: number }
  | { kind: 'cancelled'; batches: number; elapsedMs: number };

export interface RunningJob {
  jobId: number;
  readonly identity: string;
  cancel(): void;
  readonly progress: JobProgress;
  readonly promise: Promise<JobTerminal>;
}

/** Drive one accurate-drape job to completion through bounded batches.
 * Cancellation is exact: the driver stops issuing batches after the current
 * one resolves, so a cancel takes effect within one batch (a bounded,
 * documented latency) and never corrupts kernel state. */
export function runAccurateJob(
  jobId: number,
  identity: string,
  baseRequest: DrapeWorkRequest,
  executor: BatchExecutor,
  onProgress: (progress: JobProgress) => void,
): RunningJob {
  let cancelled = false;
  const progress: JobProgress = {
    jobId,
    stepIndex: 0,
    maxTotalSteps: baseRequest.drape.solver.maxTotalSteps,
    stage: 'stitching',
    batchCount: 0,
  };
  const startedAt = Date.now();

  const promise = (async (): Promise<JobTerminal> => {
    let resume: DrapeJobState | null = null;
    let batches = 0;
    for (;;) {
      if (cancelled) {
        return { kind: 'cancelled', batches, elapsedMs: Date.now() - startedAt };
      }
      // Batch size comes from the request itself, never overridden here:
      // resume chains diverge slightly from uninterrupted runs, so the
      // effective batchSteps must match what participates in cache identity.
      const request: DrapeWorkRequest = {
        ...baseRequest,
        ...(resume ? { resume } : {}),
      };
      let response: DrapeWorkResponse;
      try {
        response = await executor.execute(jobId, request);
      } catch (error) {
        return {
          kind: 'failed',
          response: null,
          reason: error instanceof Error ? error.message : String(error),
          batches,
          elapsedMs: Date.now() - startedAt,
        };
      }
      batches += 1;
      progress.batchCount = batches;
      progress.stepIndex = response.state.stepIndex;
      progress.stage = response.state.stage;
      // A cancel issued while the batch was in flight wins over the batch
      // outcome: the caller has explicitly disowned this work.
      if (cancelled) {
        return { kind: 'cancelled', batches, elapsedMs: Date.now() - startedAt };
      }
      onProgress({ ...progress });
      if (response.status === 'in-progress') {
        resume = response.state;
        continue;
      }
      const elapsedMs = Date.now() - startedAt;
      if (response.status === 'equilibrium') {
        return { kind: 'equilibrium', response, batches, elapsedMs };
      }
      if (response.status === 'incomplete-step-limit') {
        return { kind: 'incomplete', response, batches, elapsedMs };
      }
      return {
        kind: 'failed',
        response,
        reason: response.diagnostics.failureReason ?? 'solver reported failure',
        batches,
        elapsedMs,
      };
    }
  })();

  return {
    jobId,
    identity,
    progress,
    promise,
    cancel() {
      cancelled = true;
    },
  };
}
