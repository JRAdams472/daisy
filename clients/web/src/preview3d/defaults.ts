import type { ClothMeshOptions } from '../types/generated/ClothMeshOptions';
import type { DrapeOptions } from '../types/generated/DrapeOptions';
import type { PreviewOptions } from '../types/generated/PreviewOptions';

/**
 * Client-visible defaults mirroring the kernel `Default` implementations
 * exactly. The kernel requires every option field at deserialization time,
 * so callers must always send complete objects; these constants are the
 * single client-side source. If the kernel defaults change, these must be
 * updated in step — the wasm integration tests exercise behavior with these
 * values, so drift surfaces as evidence mismatches.
 *
 * Sources: rust/crates/pattern-kernel/src/wrap.rs (PreviewOptions),
 * cloth.rs (ClothMeshOptions), drape.rs (DrapeFabricSettings,
 * DrapeSolverSettings).
 */
export const DEFAULT_PREVIEW_OPTIONS: PreviewOptions = {
  gridRows: 32,
  gridColumns: 32,
  seamSamples: 32,
  sectionSteps: 128,
  formRingSteps: 48,
  shoulderAlignmentRadiusMm: 140.0,
};

export const DEFAULT_CLOTH_OPTIONS: ClothMeshOptions = {
  targetEdgeLengthMm: 15.0,
  curveSteps: 24,
  maxOutputVerticesPerPiece: 12_000,
  maxTrianglesPerPiece: 24_000,
  maxStitchSamples: 256,
  stitchRestLengthMm: 1.0,
  dartRootProjectionToleranceMm: 5.0,
};

/**
 * Contact thickness used when the user enables self-collision in the preview
 * panel (#65). The measured viable envelope for canonical garments at 25 mm
 * mesh is 0.4-1.2 mm: 0.5 mm and 1.0 mm reach equilibrium with zero final
 * crossings, 1.5 mm never converges, and the 2.0 mm legacy scalar default
 * fails explicitly because interleaved panels cannot separate at that
 * thickness. 1.0 mm is the mid-envelope validated value (see
 * docs/evidence/33-cloth-solver-scale/README.md, "Measured thickness
 * envelope"). Enabling self-collision at the legacy default would fail on
 * first use, so the control pairs the toggle with this thickness and says so.
 */
export const SELF_COLLISION_CONTACT_THICKNESS_MM = 1.0;

export const DEFAULT_DRAPE_OPTIONS: DrapeOptions = {
  fabric: {
    materialPreset: null,
    material: null,
    surfaceDensityGsm: 150.0,
    stretchCompliance: 1.0e-6,
    warpStretchScale: 0.8,
    weftStretchScale: 1.2,
    bendCompliance: 1.0e-4,
    damping: 30.0,
    friction: 0.5,
    contactThicknessMm: 2.0,
    stitchCompliance: 0.0,
    selfCollision: false,
  },
  solver: {
    timestepHz: 480.0,
    iterations: 32,
    maxTotalSteps: 2400,
    batchSteps: 120,
    stitchSteps: 240,
    stitchGravityScale: 0.1,
    releaseSteps: 240,
    equilibriumVelocityMmPerS: 2.0,
    equilibriumWindowSteps: 60,
    collisionWorkScale: 1.0,
    attachmentCompliance: 1.0e-4,
    closureMode: 'mirror-centre',
    persistentPinsPerInstance: 0,
  },
};
