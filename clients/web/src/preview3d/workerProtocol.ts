import type { DrapeWorkRequest } from '../types/generated/DrapeWorkRequest';
import type { DrapeWorkResponse } from '../types/generated/DrapeWorkResponse';

/** Messages from the main thread to the drape worker. The kernel is
 * stateless, so every batch carries the full request including resume state;
 * cancellation is simply the main thread withholding further batches. */
export type DrapeWorkerCommand =
  | { type: 'init' }
  | { type: 'batch'; jobId: number; request: DrapeWorkRequest };

export type DrapeWorkerEvent =
  | { type: 'ready' }
  | { type: 'init-error'; message: string }
  | { type: 'batch-done'; jobId: number; response: DrapeWorkResponse }
  | { type: 'batch-error'; jobId: number; message: string };
