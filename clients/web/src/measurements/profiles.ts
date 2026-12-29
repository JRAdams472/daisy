import type { MeasurementRegistry, PatternDefinition, SizeChart } from '../types';

export interface MeasurementProfile {
  id: string;
  name: string;
  values: Record<string, number>;
  notes?: string;
}

export interface ValidationIssue {
  key: string;
  severity: 'error' | 'warning';
  message: string;
}

export function isDimensionlessMeasurement(key: string): boolean {
  // Schema-v0 uses sizeIndex as a dimensionless grading-size selector. Lengths
  // remain canonical millimetres; this selector is never unit-converted.
  return key === 'sizeIndex';
}

export function measurementKeysForPattern(definition: PatternDefinition, values: Record<string, number> = {}): string[] {
  const schemaKeys = Object.entries(definition.parameters)
    .filter(([, parameter]) => parameter.kind === 'body')
    .map(([key]) => key);
  const extras = Object.keys(values).filter((key) => !schemaKeys.includes(key));
  return [...schemaKeys, ...extras].sort((a, b) => a.localeCompare(b));
}

/**
 * Profile creation from a chart size uses the registry-owned standard size
 * chart — one authoritative meaning per named size across all garments, per
 * docs/cad-modernization/measurement-registry-and-grading.md (grading
 * decision D). Keys the pattern does not declare as body parameters are
 * omitted even when charted; pattern body keys always resolve because the
 * chart covers exactly the canonical key set (integrity-tested in the kernel).
 * Unknown size names fail closed — they are a programming error, never user
 * input, so throwing here surfaces the defect rather than seeding bad data.
 */
export function createProfileFromSize(
  definition: PatternDefinition,
  chart: SizeChart,
  sizeName: string,
  name = `Standard size ${sizeName}`,
  id = `profile-${Date.now()}`,
): MeasurementProfile {
  const size = chart.sizes.find((candidate) => candidate.name === sizeName);
  if (!size) {
    throw new Error(
      `unknown size "${sizeName}"; the standard chart defines: ${chart.sizes.map((candidate) => candidate.name).join(', ')}`,
    );
  }
  const values: Record<string, number> = {};
  for (const [key, parameter] of Object.entries(definition.parameters)) {
    if (parameter.kind !== 'body') continue;
    const charted = size.measurements[key];
    if (typeof charted === 'number') {
      values[key] = charted;
    } else if (typeof parameter.defaultMm === 'number') {
      values[key] = parameter.defaultMm;
    }
  }
  return { id, name, values };
}

/**
 * Legacy default: the registry reference body, identical to chart size 12
 * (integrity-tested in the kernel). Retained for callers that predate the
 * chart; new profile creation should offer explicit sizes.
 */
export function createDefaultProfile(
  definition: PatternDefinition,
  registry: MeasurementRegistry,
  name = 'Standard size 12',
  id = `profile-${Date.now()}`,
): MeasurementProfile {
  const values: Record<string, number> = {};
  for (const [key, parameter] of Object.entries(definition.parameters)) {
    if (parameter.kind !== 'body') continue;
    const entry = registry.entries.find((candidate) => candidate.key === key);
    if (entry) {
      values[key] = entry.syntheticDefaultMm;
    } else if (typeof parameter.defaultMm === 'number') {
      values[key] = parameter.defaultMm;
    }
  }
  return { id, name, values };
}

export function validateMeasurementKey(key: string): boolean {
  return /^[A-Za-z_][A-Za-z0-9_]*$/.test(key);
}

export function validateProfile(
  profile: MeasurementProfile,
  definition: PatternDefinition,
  registry?: MeasurementRegistry,
): ValidationIssue[] {
  const issues: ValidationIssue[] = [];
  if (!profile.name.trim()) issues.push({ key: 'name', severity: 'error', message: 'Profile name cannot be empty' });

  for (const [key, value] of Object.entries(profile.values)) {
    if (!validateMeasurementKey(key)) {
      issues.push({ key, severity: 'error', message: `${key} is not a valid measurement key` });
    }
    if (!Number.isFinite(value) || value <= 0) {
      issues.push({ key, severity: 'error', message: `${key} must be a positive finite number` });
    }
    const parameter = definition.parameters[key];
    if (!parameter) {
      issues.push({ key, severity: 'warning', message: `${key} is not used by this pattern` });
      continue;
    }
    if (!isDimensionlessMeasurement(key)) {
      if (typeof parameter.minMm === 'number' && value < parameter.minMm) {
        issues.push({ key, severity: 'warning', message: `${key} is below the drafting range (${parameter.minMm}-${parameter.maxMm ?? 'unbounded'} mm)` });
      } else if (typeof parameter.maxMm === 'number' && value > parameter.maxMm) {
        issues.push({ key, severity: 'warning', message: `${key} is above the drafting range (${parameter.minMm ?? 0}-${parameter.maxMm} mm)` });
      }
    }
    // Registry plausible ranges warn but never hard-fail (bodies vary);
    // unknown keys warn rather than being silently accepted as body data.
    if (registry) {
      const entry = registry.entries.find((candidate) => candidate.key === key);
      if (!entry) {
        issues.push({ key, severity: 'warning', message: `${key} is not a registered measurement key` });
      } else {
        const [low, high] = entry.plausibleRangeMm;
        if (value < low || value > high) {
          issues.push({
            key,
            severity: 'warning',
            message: `${key} is outside the plausible range for ${entry.name} (${low}-${high}${entry.dimension === 'dimensionless' ? '' : ' mm'})`,
          });
        }
      }
    }
  }

  const waist = profile.values.waist;
  const hip = profile.values.hip;
  if (waist > 0 && hip > 0 && hip < waist) {
    issues.push({ key: 'hip', severity: 'warning', message: 'Hip is smaller than waist' });
  }
  const hipDepth = profile.values.hipDepth;
  const skirtLength = profile.values.skirtLength;
  if (hipDepth > 0 && skirtLength > 0 && hipDepth >= skirtLength) {
    issues.push({ key: 'hipDepth', severity: 'warning', message: 'Hip depth should be less than skirt length' });
  }
  return issues;
}

export function hasValidationErrors(issues: ValidationIssue[]): boolean {
  return issues.some((issue) => issue.severity === 'error');
}
