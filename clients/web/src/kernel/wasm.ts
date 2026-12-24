import init, { performKernelWork as performKernelWorkWasm, schemaVersion } from '../kernel-wasm/pattern_kernel';
import type { KernelWorkRequest, KernelWorkResponse } from '../types';

export interface Kernel {
  schemaVersion: number;
  performKernelWork(request: KernelWorkRequest): KernelWorkResponse;
}

let kernelPromise: Promise<Kernel> | null = null;

/** Initialize the Rust kernel once. Evaluation/geometry semantics never fall back to TypeScript. */
export function loadKernel(): Promise<Kernel> {
  kernelPromise ??= (async () => {
    await init();
    return {
      schemaVersion: schemaVersion(),
      performKernelWork(request: KernelWorkRequest): KernelWorkResponse {
        const json = performKernelWorkWasm(JSON.stringify(request));
        return JSON.parse(json) as KernelWorkResponse;
      },
    };
  })();
  return kernelPromise;
}

/** Test hook: replace the singleton with a mocked kernel. Not used by production code. */
export function installKernelForTests(kernel: Kernel | null) {
  kernelPromise = kernel ? Promise.resolve(kernel) : null;
}
