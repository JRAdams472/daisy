import { readFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import { initSync, measurementRegistry, performKernelWork, schemaVersion, validateMeasurementValues } from '../kernel-wasm/pattern_kernel';
import type { KernelWorkRequest, KernelWorkResponse, PatternDefinition } from '../types';

function readJson(path: string) {
  return JSON.parse(readFileSync(path, 'utf8'));
}

function request(pattern: PatternDefinition, overrides: Record<string, number> = {}): KernelWorkRequest {
  return { pattern, evaluation: { units: 'metric', overrides, pointDeltas: {} }, print: null };
}

function work(req: KernelWorkRequest): KernelWorkResponse {
  return JSON.parse(performKernelWork(JSON.stringify(req))) as KernelWorkResponse;
}

describe('real Rust WASM kernel boundary', () => {
  beforeAll(() => {
    const bytes = readFileSync('src/kernel-wasm/pattern_kernel_bg.wasm');
    initSync({ module: bytes });
  });

  it('exposes the schema version and evaluates all canonical starter definitions', () => {
    expect(schemaVersion()).toBe(1);
    for (const name of ['skirt', 'bodice', 'trouser']) {
      const pattern = readJson(`../../data/patterns/${name}.json`) as PatternDefinition;
      const overrides = Object.fromEntries(Object.entries(pattern.parameters)
        .filter(([, parameter]) => parameter.kind === 'body' && typeof parameter.defaultMm === 'number')
        .map(([key, parameter]) => [key, parameter.defaultMm!]));
      const response = work(request(pattern, overrides));
      expect(Object.keys(response.evaluation.points).length).toBeGreaterThan(10);
      expect(response.render.pieces.length).toBeGreaterThan(0);
      expect(response.print ?? null).toBeNull();
    }
  });


  it('exposes the measurement registry through the wasm boundary', () => {
    const registry = JSON.parse(measurementRegistry()) as import('../types').MeasurementRegistry;
    expect(registry.registryVersion).toBe(1);
    expect(registry.entries.length).toBe(17);
    const hip = registry.entries.find((entry) => entry.key === 'hip');
    expect(hip?.syntheticDefaultMm).toBe(940);
    expect(hip?.bodyData).toBe(true);
    expect(hip?.instruction.length).toBeGreaterThan(10);
    const sizeIndex = registry.entries.find((entry) => entry.key === 'sizeIndex');
    expect(sizeIndex?.dimension).toBe('dimensionless');
    expect(sizeIndex?.bodyData).toBe(false);
  });

  it('validates measurement values through the wasm boundary with registry severity rules', () => {
    const issues = JSON.parse(validateMeasurementValues(JSON.stringify({
      waist: 680,
      hip: 100,
      unknownKey: 500,
      bust: -1,
    }))) as import('../types').RegistryIssue[];
    expect(issues.find((issue) => issue.key === 'waist')).toBeUndefined();
    expect(issues.find((issue) => issue.key === 'hip')?.severity).toBe('warning');
    expect(issues.find((issue) => issue.key === 'unknownKey')?.severity).toBe('warning');
    expect(issues.find((issue) => issue.key === 'bust')?.severity).toBe('error');
  });

  it('matches the Rust golden point oracle within 0.01 mm', () => {
    const fixture = readJson('../../rust/crates/pattern-kernel/tests/fixtures/skirt-size12-metric.json');
    const response = work(request(fixture.definition as PatternDefinition, fixture.measurements));
    const expected = fixture.expectedPoints as Record<string, { x: number; y: number }>;
    expect(Object.keys(response.evaluation.points)).toHaveLength(Object.keys(expected).length);
    for (const [name, point] of Object.entries(expected)) {
      const actual = response.evaluation.points[name];
      expect(actual, name).toBeDefined();
      expect(Math.abs(actual.x - point.x), name).toBeLessThanOrEqual(0.01);
      expect(Math.abs(actual.y - point.y), name).toBeLessThanOrEqual(0.01);
    }
  });

  it('reproduces the v1 golden op fixtures through the WASM boundary', () => {
    const fixture = readJson('../../data/golden/ops-size12.json');
    for (const fixtureCase of fixture.cases) {
      const pattern = readJson(`../../data/patterns/${fixtureCase.base}.json`) as PatternDefinition;
      pattern.ops = fixtureCase.ops;
      const response = work(request(pattern, fixtureCase.measurements));
      for (const [name, point] of Object.entries(fixtureCase.points as Record<string, { x: number; y: number }>)) {
        const actual = response.evaluation.points[name];
        expect(actual, `${fixtureCase.name}:${name}`).toBeDefined();
        expect(Math.abs(actual.x - point.x), `${fixtureCase.name}:${name}`).toBeLessThanOrEqual(0.01);
        expect(Math.abs(actual.y - point.y), `${fixtureCase.name}:${name}`).toBeLessThanOrEqual(0.01);
      }
      if (fixtureCase.name === 'sleeve') {
        expect(response.render.pieces.some((piece) => piece.name === 'Sleeve')).toBe(true);
      }
      if (fixtureCase.name === 'ruffle') {
        expect(response.render.pieces.some((piece) => piece.name.includes('Ruffle'))).toBe(true);
      }
    }
  });

  it('rejects invalid op invocations with controlled errors', () => {
    const pattern = readJson('../../data/patterns/skirt.json') as PatternDefinition;
    pattern.ops = [{ kind: 'gathering', params: {} }];
    expect(() => work(request(pattern))).toThrow(/Unknown op kind|error/i);
  });

  it('returns controlled evaluation errors instead of panicking', () => {
    const pattern = readJson('../../data/patterns/skirt.json') as PatternDefinition;
    const first = Object.keys(pattern.points)[0];
    pattern.points[first].x = 'unknownMeasurement +';
    expect(() => work(request(pattern))).toThrow(/error|unknown|expected/i);
  });
});
