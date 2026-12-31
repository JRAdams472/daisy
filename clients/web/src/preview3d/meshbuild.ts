import type { GarmentDrapeArtifact } from '../types/generated/GarmentDrapeArtifact';
import type { GarmentPreview } from '../types/generated/GarmentPreview';
import type { Mesh } from '../types/generated/Mesh';
import type { Vec3 } from '../types/generated/Vec3';

export interface RenderMeshData {
  /** Interleaved xyz positions in millimetres, y-up converted for display. */
  positions: Float32Array;
  /** Smooth vertex normals, same length as positions. */
  normals: Float32Array;
  indices: Uint32Array;
  instanceId: string;
  colorKey: string;
  mirrored: boolean;
  /** Flat-pattern UV coordinates in millimetres, interleaved xy pairs, when
   * the source artifact carries them (accurate mode). Null when unavailable
   * (fast mode) — renderers must use the documented solid-color fallback
   * rather than guessing orientation (#34). */
  uvsMm: Float32Array | null;
  /** Warp direction in UV space when known, else null. */
  warpAxisUv: { x: number; y: number } | null;
}

export class MeshPayloadError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'MeshPayloadError';
  }
}

const MAX_VERTICES = 200_000;
const MAX_TRIANGLES = 400_000;

function validatePositions(positions: Array<Vec3>, label: string): void {
  if (positions.length === 0) {
    throw new MeshPayloadError(`${label}: mesh has no vertices`);
  }
  if (positions.length > MAX_VERTICES) {
    throw new MeshPayloadError(`${label}: mesh vertex count ${positions.length} exceeds the supported limit`);
  }
  for (const position of positions) {
    if (!Number.isFinite(position.x) || !Number.isFinite(position.y) || !Number.isFinite(position.z)) {
      throw new MeshPayloadError(`${label}: mesh contains non-finite vertex positions`);
    }
    if (Math.abs(position.x) > 100_000 || Math.abs(position.y) > 100_000 || Math.abs(position.z) > 100_000) {
      throw new MeshPayloadError(`${label}: mesh vertex positions exceed plausible millimetre bounds`);
    }
  }
}

function validateTriangles(
  triangles: Array<[number, number, number]>,
  vertexCount: number,
  label: string,
): void {
  if (triangles.length > MAX_TRIANGLES) {
    throw new MeshPayloadError(`${label}: mesh triangle count ${triangles.length} exceeds the supported limit`);
  }
  for (const triangle of triangles) {
    for (const index of triangle) {
      if (!Number.isInteger(index) || index < 0 || index >= vertexCount) {
        throw new MeshPayloadError(`${label}: triangle index ${index} out of range for ${vertexCount} vertices`);
      }
    }
  }
}

/** Coordinate conversion: the kernel frame is x right, y back-to-front,
 * z vertical, millimetres. The viewer uses y-up (three.js convention), so
 * kernel (x, y, z) maps to view (x, z, -y). The z-flip preserves handedness
 * so triangle winding and normals stay consistent. */
function toView(position: Vec3): [number, number, number] {
  return [position.x, position.z, -position.y];
}

/** Area-weighted smooth vertex normals in view coordinates. */
export function computeSmoothNormals(positions: Float32Array, indices: Uint32Array): Float32Array {
  const normals = new Float32Array(positions.length);
  for (let face = 0; face < indices.length; face += 3) {
    const a = indices[face] * 3;
    const b = indices[face + 1] * 3;
    const c = indices[face + 2] * 3;
    const abx = positions[b] - positions[a];
    const aby = positions[b + 1] - positions[a + 1];
    const abz = positions[b + 2] - positions[a + 2];
    const acx = positions[c] - positions[a];
    const acy = positions[c + 1] - positions[a + 1];
    const acz = positions[c + 2] - positions[a + 2];
    const nx = aby * acz - abz * acy;
    const ny = abz * acx - abx * acz;
    const nz = abx * acy - aby * acx;
    for (const corner of [a, b, c]) {
      normals[corner] += nx;
      normals[corner + 1] += ny;
      normals[corner + 2] += nz;
    }
  }
  for (let index = 0; index < normals.length; index += 3) {
    const length = Math.hypot(normals[index], normals[index + 1], normals[index + 2]);
    if (length > 1e-12) {
      normals[index] /= length;
      normals[index + 1] /= length;
      normals[index + 2] /= length;
    } else {
      normals[index + 1] = 1;
    }
  }
  return normals;
}

function buildMeshData(
  positionsMm: Array<Vec3>,
  triangles: Array<[number, number, number]>,
  instanceId: string,
  colorKey: string,
  mirrored: boolean,
  label: string,
  uvsMmInput?: Array<{ x: number; y: number }> | null,
  warpAxisUv?: { x: number; y: number } | null,
): RenderMeshData {
  validatePositions(positionsMm, label);
  validateTriangles(triangles, positionsMm.length, label);
  const positions = new Float32Array(positionsMm.length * 3);
  for (let index = 0; index < positionsMm.length; index += 1) {
    const [x, y, z] = toView(positionsMm[index]);
    positions[index * 3] = x;
    positions[index * 3 + 1] = y;
    positions[index * 3 + 2] = z;
  }
  const indices = new Uint32Array(triangles.length * 3);
  for (let face = 0; face < triangles.length; face += 1) {
    // Mirrored instances reverse winding per the N8 convention; reverse
    // back here so front faces are consistent for rendering. This is a
    // visual-only transform and does not mutate kernel topology.
    const triangle = triangles[face];
    indices[face * 3] = triangle[0];
    indices[face * 3 + 1] = mirrored ? triangle[2] : triangle[1];
    indices[face * 3 + 2] = mirrored ? triangle[1] : triangle[2];
  }
  let uvsMm: Float32Array | null = null;
  if (uvsMmInput && uvsMmInput.length === positionsMm.length) {
    uvsMm = new Float32Array(positionsMm.length * 2);
    let finite = true;
    for (let index = 0; index < positionsMm.length; index += 1) {
      const uv = uvsMmInput[index];
      if (!Number.isFinite(uv.x) || !Number.isFinite(uv.y)) {
        finite = false;
        break;
      }
      uvsMm[index * 2] = uv.x;
      uvsMm[index * 2 + 1] = uv.y;
    }
    // Malformed or non-finite UV data degrades to the documented fallback
    // rather than producing shader garbage (#34 negative case).
    if (!finite) uvsMm = null;
  }
  return {
    positions,
    normals: computeSmoothNormals(positions, indices),
    indices,
    instanceId,
    colorKey,
    mirrored,
    uvsMm,
    warpAxisUv: uvsMm ? warpAxisUv ?? null : null,
  };
}

export interface FastPreviewScene {
  pieces: RenderMeshData[];
  form: RenderMeshData | null;
  approximate: true;
}

/** Convert the N7 fast preview artifact into render-ready meshes. The form
 * mesh renders as a translucent reference volume, pieces as opaque cloth. */
export function buildFastScene(preview: GarmentPreview): FastPreviewScene {
  if (!preview || !Array.isArray(preview.pieces)) {
    throw new MeshPayloadError('fast preview payload is missing pieces');
  }
  const pieces = preview.pieces.map((piece) =>
    buildMeshData(
      piece.mesh.vertices,
      piece.mesh.triangles,
      piece.instanceId,
      piece.pieceId,
      piece.side === 'left',
      `piece ${piece.instanceId}`,
    ),
  );
  const form = preview.form
    ? buildMeshData(preview.form.vertices, preview.form.triangles, 'dress-form', 'dress-form', false, 'dress form')
    : null;
  return { pieces, form, approximate: true };
}

/** Convert the N9 accurate drape artifact into render-ready meshes. */
export function buildAccurateScene(artifact: GarmentDrapeArtifact): { pieces: RenderMeshData[] } {
  if (!artifact || !Array.isArray(artifact.instances)) {
    throw new MeshPayloadError('accurate drape payload is missing instances');
  }
  const pieces = artifact.instances.map((instance) =>
    buildMeshData(
      instance.positionsMm,
      instance.triangles,
      instance.instanceId,
      instance.sourcePieceId,
      instance.mirroredAcrossCentre,
      `instance ${instance.instanceId}`,
      instance.uvsMm,
      instance.warpAxisUv,
    ),
  );
  return { pieces };
}

/** Deterministic piece color palette: keyed by piece id so mirrored sides
 * share a color and colors are stable across runs and modes. */
const PIECE_PALETTE = [
  '#7f9ccb', '#c98a6b', '#79b791', '#b583c9', '#c9c25e', '#6bc9c2', '#c96b8a', '#9cc96b',
];

export function colorForPiece(colorKey: string): string {
  let hash = 0;
  for (let index = 0; index < colorKey.length; index += 1) {
    hash = (Math.imul(hash, 31) + colorKey.charCodeAt(index)) >>> 0;
  }
  return PIECE_PALETTE[hash % PIECE_PALETTE.length];
}
