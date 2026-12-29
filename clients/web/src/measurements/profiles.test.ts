import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { MeasurementRegistry, PatternDefinition } from '../types';
import { createDefaultProfile, createProfileFromSize, isDimensionlessMeasurement, measurementKeysForPattern, validateProfile } from './profiles';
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

describe('createProfileFromSize (#43)', () => {
  const chart = JSON.parse(readFileSync('../../data/size-chart-v1.json', 'utf8')) as import('../types').SizeChart;
  const registry = JSON.parse(readFileSync('../../data/measurement-registry-v1.json', 'utf8')) as import('../types').MeasurementRegistry;

  function bodiceDefinition(): import('../types').PatternDefinition {
    return JSON.parse(readFileSync('../../data/patterns/bodice.json', 'utf8')) as import('../types').PatternDefinition;
  }

  it('seeds every body key from the chart entry, not per-pattern defaults', () => {
    const profile = createProfileFromSize(bodiceDefinition(), chart, '16', 'test', 'test-id');
    const size16 = chart.sizes.find((size) => size.name === '16')!;
    expect(profile.values.bust).toBe(size16.measurements.bust);
    expect(profile.values.waist).toBe(size16.measurements.waist);
    expect(profile.values.sizeIndex).toBe(16);
    expect(profile.values.bust).toBe(880 + 20 * 4);
  });

  it('produces one consistent body across all three canonical garments', () => {
    // The core acceptance claim: size 12 means one thing everywhere.
    for (const garment of ['skirt', 'bodice', 'trouser']) {
      const definition = JSON.parse(readFileSync(`../../data/patterns/${garment}.json`, 'utf8')) as import('../types').PatternDefinition;
      const profile = createProfileFromSize(definition, chart, '12', 'test', 'test-id');
      for (const [key, value] of Object.entries(profile.values)) {
        if (key === 'sizeIndex') continue;
        const entry = registry.entries.find((candidate) => candidate.key === key);
        if (entry?.bodyData) {
          expect(value, `${garment}.${key}`).toBe(entry.syntheticDefaultMm);
        }
      }
    }
  });

  it('fails closed on unknown size names listing what exists', () => {
    expect(() => createProfileFromSize(bodiceDefinition(), chart, '13')).toThrow(/unknown size "13".*12/);
  });

  it('seeding passes registry validation with zero warnings for charted keys', () => {
    const definition = bodiceDefinition();
    for (const sizeName of ['8', '12', '24']) {
      const profile = createProfileFromSize(definition, chart, sizeName, 'test', 'test-id');
      const issues = validateProfile(profile, definition, registry);
      const rangeWarnings = issues.filter((issue) => issue.message.includes('plausible range'));
      expect(rangeWarnings, `size ${sizeName}: ${JSON.stringify(rangeWarnings)}`).toHaveLength(0);
    }
  });
});
