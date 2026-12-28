import type { MeasurementRegistry, PatternDefinition } from '../types';
import { createDefaultProfile, MeasurementProfile, validateMeasurementKey } from './profiles';

const STORAGE_KEY = 'daisy:measurement-profiles:v1';

export function loadProfiles(definition: PatternDefinition, registry: MeasurementRegistry): MeasurementProfile[] {
  const fallback = () => [createDefaultProfile(definition, registry, 'Standard size 12', 'profile-default')];
  try {
    if (typeof localStorage === 'undefined') return fallback();
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return fallback();
    const parsed = JSON.parse(raw) as unknown;
    if (!Array.isArray(parsed)) return fallback();
    const profiles = parsed.filter(isMeasurementProfile);
    return profiles.length > 0 ? profiles : fallback();
  } catch {
    return fallback();
  }
}

export function saveProfiles(profiles: MeasurementProfile[]): void {
  try {
    if (typeof localStorage !== 'undefined') localStorage.setItem(STORAGE_KEY, JSON.stringify(profiles));
  } catch {
    // Persistence is best-effort; editing must remain usable without storage.
  }
}

function isMeasurementProfile(value: unknown): value is MeasurementProfile {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.id !== 'string' || typeof candidate.name !== 'string') return false;
  if (typeof candidate.values !== 'object' || candidate.values === null || Array.isArray(candidate.values)) return false;
  return Object.entries(candidate.values as Record<string, unknown>).every(
    ([key, measurement]) => validateMeasurementKey(key) && typeof measurement === 'number' && Number.isFinite(measurement) && measurement > 0,
  );
}

export function exportProfileJson(profile: MeasurementProfile): string {
  return JSON.stringify(profile, null, 2);
}

export function importProfileJson(raw: string): MeasurementProfile {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (error) {
    throw new Error(`Invalid profile JSON: ${error instanceof Error ? error.message : 'not valid JSON'}`);
  }
  if (!isMeasurementProfile(parsed)) {
    throw new Error('Invalid profile JSON: expected id, name, and positive finite numeric values');
  }
  return parsed;
}
