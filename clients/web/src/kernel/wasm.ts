import init, {
  measurementRegistry as measurementRegistryWasm,
  sizeChart as sizeChartWasm,
  performKernelWork as performKernelWorkWasm,
  schemaVersion,
  validateMeasurementValues as validateMeasurementValuesWasm,
  importMeasurements as importMeasurementsWasm,
} from '../kernel-wasm/pattern_kernel';
import type { KernelWorkRequest, KernelWorkResponse, MeasurementImportResult, MeasurementRegistry, RegistryIssue, SizeChart } from '../types';

export interface Kernel {
  schemaVersion: number;
  performKernelWork(request: KernelWorkRequest): KernelWorkResponse;
  measurementRegistry(): MeasurementRegistry;
  sizeChart(): SizeChart;
  validateMeasurementValues(values: Record<string, number>): RegistryIssue[];
  importMeasurements(xml: string): MeasurementImportResult;
}

let kernelPromise: Promise<Kernel> | null = null;
let registryCache: MeasurementRegistry | null = null;
let chartCache: SizeChart | null = null;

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
      sizeChart(): SizeChart {
        chartCache ??= JSON.parse(sizeChartWasm()) as SizeChart;
        return chartCache;
      },
      validateMeasurementValues(values: Record<string, number>): RegistryIssue[] {
        return JSON.parse(validateMeasurementValuesWasm(JSON.stringify(values))) as RegistryIssue[];
      },
      importMeasurements(xml: string): MeasurementImportResult {
        return JSON.parse(importMeasurementsWasm(xml)) as MeasurementImportResult;
      },
    };
  })();
  return kernelPromise;
}

/** Test hook: replace the singleton with a mocked kernel. Not used by production code. */
export function installKernelForTests(kernel: Kernel | null) {
  kernelPromise = kernel ? Promise.resolve(kernel) : null;
}
