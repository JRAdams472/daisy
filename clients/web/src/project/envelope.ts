import type { ServerDeltaReference, ServerPatternReference } from '../api/client';
import type { PatternDefinition, UnitSystem, Vec2 } from '../types';

export const PROJECT_KIND = 'daisy-project';
export const PROJECT_VERSION = 1;
const STORAGE_KEY = 'daisy:project-autosave:v1';

export interface ProjectEnvelope {
  kind: typeof PROJECT_KIND;
  version: typeof PROJECT_VERSION;
  pattern: PatternDefinition;
  pointDeltas: Record<string, Vec2>;
  activeProfileId: string;
  units: UnitSystem;
  serverPatternId: number | null;
  serverPattern: ServerPatternReference | null;
  serverDelta: ServerDeltaReference | null;
  updatedAt: string;
}

export function createProjectEnvelope(input: {
  pattern: PatternDefinition;
  pointDeltas?: Record<string, Vec2>;
  activeProfileId?: string;
  units?: UnitSystem;
  serverPatternId?: number | null;
  serverPattern?: ServerPatternReference | null;
  serverDelta?: ServerDeltaReference | null;
}): ProjectEnvelope {
  const serverPattern = input.serverPattern ?? (input.serverPatternId == null ? null : {
    id: input.serverPatternId,
    status: 'private',
  });
  return {
    kind: PROJECT_KIND,
    version: PROJECT_VERSION,
    pattern: input.pattern,
    pointDeltas: input.pointDeltas ?? {},
    activeProfileId: input.activeProfileId ?? 'profile-default',
    units: input.units ?? 'metric',
    serverPatternId: serverPattern?.id ?? null,
    serverPattern,
    serverDelta: input.serverDelta ?? null,
    updatedAt: new Date().toISOString(),
  };
}

function isVec2(value: unknown): value is Vec2 {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return typeof candidate.x === 'number' && Number.isFinite(candidate.x) && typeof candidate.y === 'number' && Number.isFinite(candidate.y);
}

function looksLikeServerPatternReference(value: unknown): value is ServerPatternReference {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.id === 'number' &&
    Number.isInteger(candidate.id) &&
    candidate.id > 0 &&
    (candidate.ownerUserId === undefined || candidate.ownerUserId === null || (typeof candidate.ownerUserId === 'number' && Number.isInteger(candidate.ownerUserId))) &&
    typeof candidate.status === 'string' &&
    candidate.status.length > 0
  );
}

function looksLikeServerDeltaReference(value: unknown): value is ServerDeltaReference {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false;
  return typeof (value as Record<string, unknown>).stale === 'boolean';
}

function looksLikePattern(value: unknown): value is PatternDefinition {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false;
  const candidate = value as Record<string, unknown>;
  return (
    candidate.schemaVersion === 1 &&
    typeof candidate.meta === 'object' &&
    candidate.meta !== null &&
    typeof (candidate.meta as Record<string, unknown>).name === 'string' &&
    typeof candidate.parameters === 'object' &&
    typeof candidate.points === 'object' &&
    typeof candidate.segments === 'object' &&
    typeof candidate.curves === 'object' &&
    Array.isArray(candidate.layers) &&
    Array.isArray(candidate.pieces) &&
    Array.isArray(candidate.ops)
  );
}

export function parseProjectEnvelope(raw: string): ProjectEnvelope {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (error) {
    throw new Error(`Invalid project file: ${error instanceof Error ? error.message : 'not valid JSON'}`);
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) throw new Error('Invalid project file: expected an object');
  const candidate = parsed as Record<string, unknown>;
  if (candidate.kind !== PROJECT_KIND) throw new Error('Invalid project file: not a Daisy project');
  if (candidate.version !== PROJECT_VERSION) throw new Error(`Unsupported project version: ${String(candidate.version)}`);
  if (!looksLikePattern(candidate.pattern)) throw new Error('Invalid project file: pattern data is malformed');
  if (typeof candidate.pointDeltas !== 'object' || candidate.pointDeltas === null || Array.isArray(candidate.pointDeltas)) {
    throw new Error('Invalid project file: alteration deltas are malformed');
  }
  const pointDeltas: Record<string, Vec2> = {};
  for (const [point, delta] of Object.entries(candidate.pointDeltas as Record<string, unknown>)) {
    if (!isVec2(delta)) throw new Error(`Invalid project file: alteration delta for ${point} is malformed`);
    pointDeltas[point] = { x: delta.x, y: delta.y };
  }
  if (typeof candidate.activeProfileId !== 'string') throw new Error('Invalid project file: measurement profile selection is malformed');
  const units = candidate.units === 'imperial' ? 'imperial' : 'metric';
  const serverPatternId = typeof candidate.serverPatternId === 'number' && Number.isInteger(candidate.serverPatternId) ? candidate.serverPatternId : null;
  let serverPattern: ServerPatternReference | null = null;
  if (candidate.serverPattern !== undefined) {
    if (candidate.serverPattern !== null && !looksLikeServerPatternReference(candidate.serverPattern)) {
      throw new Error('Invalid project file: server pattern linkage is malformed');
    }
    serverPattern = candidate.serverPattern;
  } else if (serverPatternId !== null) {
    serverPattern = { id: serverPatternId, status: 'private' };
  }
  let serverDelta: ServerDeltaReference | null = null;
  if (candidate.serverDelta !== undefined) {
    if (candidate.serverDelta !== null && !looksLikeServerDeltaReference(candidate.serverDelta)) {
      throw new Error('Invalid project file: server alteration linkage is malformed');
    }
    serverDelta = candidate.serverDelta;
  }
  return {
    kind: PROJECT_KIND,
    version: PROJECT_VERSION,
    pattern: candidate.pattern,
    pointDeltas,
    activeProfileId: candidate.activeProfileId,
    units,
    serverPatternId: serverPattern?.id ?? null,
    serverPattern,
    serverDelta,
    updatedAt: typeof candidate.updatedAt === 'string' ? candidate.updatedAt : new Date().toISOString(),
  };
}

export function serializeProjectEnvelope(project: ProjectEnvelope): string {
  return JSON.stringify({ ...project, updatedAt: new Date().toISOString() }, null, 2);
}

export function saveAutosaveProject(project: ProjectEnvelope): void {
  try {
    if (typeof localStorage !== 'undefined') localStorage.setItem(STORAGE_KEY, serializeProjectEnvelope(project));
  } catch {
    // Autosave is best-effort and never blocks drafting.
  }
}

export function loadAutosaveProject(): ProjectEnvelope | null {
  try {
    if (typeof localStorage === 'undefined') return null;
    const raw = localStorage.getItem(STORAGE_KEY);
    return raw ? parseProjectEnvelope(raw) : null;
  } catch {
    return null;
  }
}

export function clearAutosaveProject(): void {
  try {
    if (typeof localStorage !== 'undefined') localStorage.removeItem(STORAGE_KEY);
  } catch {
    // Ignore storage failures.
  }
}
