import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { MeasurementRegistry, PatternDefinition } from '../types';
import { createDefaultProfile, isDimensionlessMeasurement, measurementKeysForPattern, validateProfile } from './profiles';
import { exportProfileJson, importProfileJson, loadProfiles, saveProfiles } from './storage';

const registry = JSON.parse(readFileSync('../../data/measurement-registry-v1.json', 'utf8')) as MeasurementRegistry;
const bodice = JSON.parse(readFileSync('../../data/patterns/bodice.json', 'utf8')) as PatternDefinition;
const skirt = JSON.parse(readFileSync('../../data/patterns/skirt.json', 'utf8')) as PatternDefinition;

describe('measurement profiles', () => {
  it('derives defaults and keys from schema body parameters', () => {
    const profile = createDefaultProfile(bodice, registry, 'Fixture', 'fixture');
    expect(profile.values.bust).toBe(880);
    expect(profile.values.sizeIndex).toBe(12);
    expect(measurementKeysForPattern(bodice)).toContain('sizeIndex');
    expect(isDimensionlessMeasurement('sizeIndex')).toBe(true);
    expect(isDimensionlessMeasurement('waist')).toBe(false);
  });

  it('validates range, malformed keys, unused keys, and body proportion warnings', () => {
    const profile = createDefaultProfile(skirt, registry, '', 'fixture');
    profile.values.waist = 10;
    profile.values.hip = 5;
    profile.values.bad_key = 1;
    profile.values['not valid'] = 20;
    const issues = validateProfile(profile, skirt, registry);
    expect(issues.some((issue) => issue.key === 'name' && issue.severity === 'error')).toBe(true);
    expect(issues.some((issue) => issue.key === 'hip' && issue.message.includes('smaller'))).toBe(true);
    expect(issues.some((issue) => issue.key === 'bad_key' && issue.severity === 'warning')).toBe(true);
    expect(issues.some((issue) => issue.key === 'not valid' && issue.severity === 'error')).toBe(true);
  });

  it('round-trips profiles through export, import, and local storage', () => {
    const profile = createDefaultProfile(skirt, registry, 'Round trip', 'round-trip');
    expect(importProfileJson(exportProfileJson(profile))).toEqual(profile);
    saveProfiles([profile]);
    expect(loadProfiles(skirt, registry)).toEqual([profile]);
    expect(() => importProfileJson('{"id":1}')).toThrow(/invalid/i);
    const negative = { ...profile, values: { ...profile.values, waist: -680 } };
    expect(() => importProfileJson(JSON.stringify(negative))).toThrow(/positive finite/i);
  });
});
