import type { ClothMeshOptions } from '../types/generated/ClothMeshOptions';
import type { DrapeOptions } from '../types/generated/DrapeOptions';
import type { DrapeWorkResponse } from '../types/generated/DrapeWorkResponse';
import type { EvaluationOptions } from '../types/generated/EvaluationOptions';
import type { GarmentPreview } from '../types/generated/GarmentPreview';
import type { PatternDefinition } from '../types/generated/PatternDefinition';
import type { PreviewOptions } from '../types/generated/PreviewOptions';
import { AccurateResultCache } from './cache';
import { accurateCacheKey, accurateCanonicalInput, fastPreviewKey, type AccurateJobIdentity, type FastPreviewIdentity } from './keys';
import { runAccurateJob, type BatchExecutor, type JobProgress, type JobTerminal } from './jobDriver';

export type FastPreviewState =
  | { kind: 'idle' }
  | { kind: 'loading' }
  | { kind: 'ready'; preview: GarmentPreview; key: string }
  | { kind: 'error'; message: string };

export type AccurateState =
  | { kind: 'idle' }
  | { kind: 'running'; progress: JobProgress }
  | { kind: 'complete'; response: DrapeWorkResponse; cacheHit: boolean; elapsedMs: number; batches: number }
  | { kind: 'incomplete'; response: DrapeWorkResponse; elapsedMs: number; batches: number }
  | { kind: 'failed'; reason: string; elapsedMs: number }
  | { kind: 'cancelled' }
  | { kind: 'unavailable'; reason: string };

export interface Preview3DInputs {
  pattern: PatternDefinition;
  evaluation: EvaluationOptions;
  preview: PreviewOptions;
  cloth: ClothMeshOptions;
  drape: DrapeOptions;
}

export interface Preview3DSnapshot {
  fast: FastPreviewState;
  accurate: AccurateState;
  fastKey: string;
  accurateKey: string;
  cacheEntries: number;
  cacheBytes: number;
}

type Listener = (snapshot: Preview3DSnapshot) => void;

/** Execute fast preview work. Production wires the synchronous wasm kernel;
 * tests substitute a fake. Must throw on kernel validation failure. */
export type FastPreviewExecutor = (identity: FastPreviewIdentity) => GarmentPreview;

/** Central preview state machine. Owns input identity, fast-preview results,
 * accurate-job lifecycle, cache interaction, and stale-response discard.
 * All timing/control flow lives here so React components stay thin and the
 * contract behavior is unit-testable without a browser. */
export class Preview3DController {
  private inputs: Preview3DInputs | null = null;
  private fast: FastPreviewState = { kind: 'idle' };
  private accurate: AccurateState = { kind: 'idle' };
  private fastToken = 0;
  private jobSequence = 0;
  private activeCancel: (() => void) | null = null;
  private listeners = new Set<Listener>();
  readonly cache: AccurateResultCache;

  constructor(
    private fastExecutor: FastPreviewExecutor,
    private batchExecutor: BatchExecutor,
    cache?: AccurateResultCache,
    private capabilities: { workers: boolean } = { workers: true },
  ) {
    this.cache = cache ?? new AccurateResultCache();
  }

  subscribe(listener: Listener): () => void {
    this.listeners.add(listener);
    listener(this.snapshot());
    return () => this.listeners.delete(listener);
  }

  private emit(): void {
    const snap = this.snapshot();
    for (const listener of this.listeners) listener(snap);
  }

  snapshot(): Preview3DSnapshot {
    return {
      fast: this.fast,
      accurate: this.accurate,
      fastKey: this.inputs ? fastPreviewKey(this.inputs) : '',
      accurateKey: this.inputs ? accurateCacheKey(this.inputs) : '',
      cacheEntries: this.cache.size,
      cacheBytes: this.cache.bytes,
    };
  }

  private accurateIdentity(): AccurateJobIdentity | null {
    if (!this.inputs) return null;
    return {
      pattern: this.inputs.pattern,
      evaluation: this.inputs.evaluation,
      cloth: this.inputs.cloth,
      drape: this.inputs.drape,
    };
  }

  /** Replace input identity. Any in-flight fast preview or running accurate
   * job belongs to the old inputs and is discarded; cached accurate results
   * remain valid under their own keys and are reused only when the new
   * identity matches exactly. */
  setInputs(inputs: Preview3DInputs): void {
    const previousFastKey = this.inputs ? fastPreviewKey(this.inputs) : null;
    const previousAccurateKey = this.inputs ? accurateCacheKey(this.inputs) : null;
    this.inputs = inputs;
    const nextFastKey = fastPreviewKey(inputs);
    const nextAccurateKey = accurateCacheKey(inputs);

    if (previousFastKey !== nextFastKey) {
      this.fastToken += 1;
      this.fast = { kind: 'idle' };
    }
    if (previousAccurateKey !== nextAccurateKey) {
      if (this.activeCancel) {
        this.activeCancel();
        this.activeCancel = null;
      }
      // Invalidate the job id so a late resolution from the discarded job
      // can never apply its terminal state to the new inputs.
      this.activeJobId = 0;
      this.accurate = { kind: 'idle' };
    }
    this.emit();
  }

  /** Synchronously generate the fast geometric preview. Guarded by a token
   * so a slow response belonging to stale inputs is discarded. */
  refreshFastPreview(): void {
    if (!this.inputs) return;
    const identity: FastPreviewIdentity = {
      pattern: this.inputs.pattern,
      evaluation: this.inputs.evaluation,
      preview: this.inputs.preview,
    };
    const token = ++this.fastToken;
    this.fast = { kind: 'loading' };
    this.emit();
    try {
      const preview = this.fastExecutor(identity);
      if (token !== this.fastToken) return; // inputs changed meanwhile
      this.fast = { kind: 'ready', preview, key: fastPreviewKey(identity) };
    } catch (error) {
      if (token !== this.fastToken) return;
      this.fast = { kind: 'error', message: error instanceof Error ? error.message : String(error) };
    }
    this.emit();
  }

  /** Explicit user action: start an accurate drape job. Cache is consulted
   * first; a hit completes immediately without solver work. */
  startAccurate(): void {
    const identity = this.accurateIdentity();
    if (!identity || !this.inputs) return;
    // Unsupported environment: workers are required for non-blocking
    // accurate draping. Surface an explicit unsupported state rather than
    // failing deep inside the job pipeline.
    if (!this.capabilities.workers) {
      this.accurate = { kind: 'unavailable', reason: 'this browser does not support web workers' };
      this.emit();
      return;
    }
    const key = accurateCacheKey(identity);
    const canonicalInput = accurateCanonicalInput(identity);

    if (this.activeCancel) {
      this.activeCancel();
      this.activeCancel = null;
    }

    const cached = this.cache.get(key, canonicalInput);
    if (cached) {
      this.accurate = {
        kind: 'complete',
        response: cached.response,
        cacheHit: true,
        elapsedMs: 0,
        batches: 0,
      };
      this.emit();
      return;
    }

    const jobId = ++this.jobSequence;
    const request = {
      pattern: identity.pattern,
      evaluation: identity.evaluation,
      cloth: identity.cloth,
      drape: identity.drape,
    };
    const job = runAccurateJob(jobId, key, request, this.batchExecutor, (progress) => {
      if (this.accurate.kind !== 'running' || this.activeJobId !== jobId) return;
      this.accurate = { kind: 'running', progress };
      this.emit();
    });
    this.activeJobId = jobId;
    this.activeCancel = () => job.cancel();
    this.accurate = { kind: 'running', progress: { ...job.progress } };
    this.emit();

    job.promise.then((terminal) => {
      if (this.activeJobId !== jobId) return; // superseded or inputs changed
      this.activeCancel = null;
      this.applyTerminal(key, canonicalInput, terminal);
      this.emit();
    });
  }

  private activeJobId = 0;

  private applyTerminal(key: string, canonicalInput: string, terminal: JobTerminal): void {
    if (terminal.kind === 'equilibrium') {
      this.cache.put(key, canonicalInput, terminal.response);
      this.accurate = {
        kind: 'complete',
        response: terminal.response,
        cacheHit: false,
        elapsedMs: terminal.elapsedMs,
        batches: terminal.batches,
      };
      return;
    }
    if (terminal.kind === 'incomplete') {
      // Incomplete results are deliberately NOT cached: they are valid output
      // but must never be presented as final accurate garments, and caching
      // them would forever shadow a retry with different settings.
      this.accurate = {
        kind: 'incomplete',
        response: terminal.response,
        elapsedMs: terminal.elapsedMs,
        batches: terminal.batches,
      };
      return;
    }
    if (terminal.kind === 'failed') {
      this.accurate = { kind: 'failed', reason: terminal.reason, elapsedMs: terminal.elapsedMs };
      return;
    }
    this.accurate = { kind: 'cancelled' };
  }

  cancelAccurate(): void {
    if (this.activeCancel) {
      this.activeCancel();
      this.activeCancel = null;
    }
  }

  /** Reset accurate state back to idle, e.g. user dismisses a result or
   * wants to reconfigure before retrying. */
  resetAccurate(): void {
    this.cancelAccurate();
    this.accurate = { kind: 'idle' };
    this.emit();
  }

  /** Tear down the controller: cancel in-flight work and terminate the
   * backing worker when the executor supports it. Test fakes without a
   * terminate method are simply dropped. */
  dispose(): void {
    this.cancelAccurate();
    const executor = this.batchExecutor as { terminate?: () => void };
    executor.terminate?.();
    this.listeners.clear();
  }
}
