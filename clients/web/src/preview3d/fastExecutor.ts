import type { GarmentPreview } from '../types/generated/GarmentPreview';
import type { PreviewWorkRequest } from '../types/generated/PreviewWorkRequest';
import type { Kernel } from '../kernel/wasm';
import type { FastPreviewExecutor } from './controller';

/** Kernel surface area for fast preview. The wasm module exposes
 * performPreviewWork separately from the drafting performKernelWork, so the
 * executor is wired here rather than inside the existing kernel facade. */
export interface PreviewKernelSurface {
  performPreviewWork(requestJson: string): string;
}

export function createFastPreviewExecutor(surface: PreviewKernelSurface): FastPreviewExecutor {
  return (identity) => {
    const request: PreviewWorkRequest = {
      pattern: identity.pattern,
      evaluation: identity.evaluation,
      preview: identity.preview,
    };
    const response = JSON.parse(surface.performPreviewWork(JSON.stringify(request))) as {
      preview?: GarmentPreview;
      artifact?: GarmentPreview;
    };
    const preview = response.preview ?? response.artifact;
    if (!preview) {
      throw new Error('fast preview response did not contain a garment preview');
    }
    return preview;
  };
}

/** Resolve the preview surface from the raw wasm module. Kept separate from
 * the Kernel facade in kernel/wasm.ts so the fast path can be tested against
 * the real module without booting the drafting workbench. */
export async function loadPreviewSurface(): Promise<PreviewKernelSurface> {
  const module = await import('../kernel-wasm/pattern_kernel');
  const init = module.default;
  await init();
  return { performPreviewWork: module.performPreviewWork };
}
