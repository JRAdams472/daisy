import type { PatternDefinition } from '../types';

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

export function createDefaultProfile(definition: PatternDefinition, name = 'Standard size 12', id = `profile-${Date.now()}`): MeasurementProfile {
  const values: Record<string, number> = {};
  for (const [key, parameter] of Object.entries(definition.parameters)) {
    if (parameter.kind === 'body' && typeof parameter.defaultMm === 'number') values[key] = parameter.defaultMm;
  }
  return { id, name, values };
}

export function validateMeasurementKey(key: string): boolean {
  return /^[A-Za-z_][A-Za-z0-9_]*$/.test(key);
}

export function validateProfile(profile: MeasurementProfile, definition: PatternDefinition): ValidationIssue[] {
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
