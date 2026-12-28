import init, {
  measurementRegistry as measurementRegistryWasm,
  performKernelWork as performKernelWorkWasm,
  schemaVersion,
  validateMeasurementValues as validateMeasurementValuesWasm,
} from '../kernel-wasm/pattern_kernel';
import type { KernelWorkRequest, KernelWorkResponse, MeasurementRegistry, RegistryIssue } from '../types';

export interface Kernel {
  schemaVersion: number;
  performKernelWork(request: KernelWorkRequest): KernelWorkResponse;
  measurementRegistry(): MeasurementRegistry;
  validateMeasurementValues(values: Record<string, number>): RegistryIssue[];
}

let kernelPromise: Promise<Kernel> | null = null;
let registryCache: MeasurementRegistry | null = null;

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
      measurementRegistry(): MeasurementRegistry {
        registryCache ??= JSON.parse(measurementRegistryWasm()) as MeasurementRegistry;
        return registryCache;
      },
      validateMeasurementValues(values: Record<string, number>): RegistryIssue[] {
        return JSON.parse(validateMeasurementValuesWasm(JSON.stringify(values))) as RegistryIssue[];
      },
    };
  })();
  return kernelPromise;
}

/** Test hook: replace the singleton with a mocked kernel. Not used by production code. */
export function installKernelForTests(kernel: Kernel | null) {
  kernelPromise = kernel ? Promise.resolve(kernel) : null;
}
