/// <reference lib="webworker" />
/** Web worker executing accurate-drape batches through the wasm kernel.
 * One bounded batch per message keeps cancellation latency low: the main
 * thread cancels by withholding further batch messages, so a cancel never
 * corrupts state and the next job starts cleanly. */
import init, { performDrapeWork } from '../kernel-wasm/pattern_kernel';
import type { DrapeWorkerCommand, DrapeWorkerEvent } from './workerProtocol';

declare const self: DedicatedWorkerGlobalScope;

function post(event: DrapeWorkerEvent): void {
  self.postMessage(event);
}

self.onmessage = (message: MessageEvent<DrapeWorkerCommand>) => {
  const command = message.data;
  if (command.type === 'init') {
    init()
      .then(() => post({ type: 'ready' }))
      .catch((error: unknown) => {
        post({ type: 'init-error', message: error instanceof Error ? error.message : String(error) });
      });
    return;
  }
  if (command.type === 'batch') {
    try {
      const response = JSON.parse(performDrapeWork(JSON.stringify(command.request)));
      post({ type: 'batch-done', jobId: command.jobId, response });
    } catch (error) {
      post({
        type: 'batch-error',
        jobId: command.jobId,
        message: error instanceof Error ? error.message : String(error),
      });
    }
  }
};

export {};
