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
