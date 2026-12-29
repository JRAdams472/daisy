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

describe('validation contract through the wasm boundary (#41)', () => {
  beforeAll(() => {
    const bytes = readFileSync('src/kernel-wasm/pattern_kernel_bg.wasm');
    initSync({ module: bytes });
  });

  function bowtiePattern(allowanceMm: number = 10): PatternDefinition {
    const base = readJson('../../data/patterns/skirt.json') as PatternDefinition;
    const template = base.pieces[0];
    const point = (layer: string, x: string, y: string) => ({ layer, x, y, roles: [] });
    return {
      ...base,
      pieces: [{
        ...template,
        id: 'bowtie-piece',
        boundary: [
          { edge: { points: ['BOWA', 'BOWB'] }, allowanceMm },
          { edge: { points: ['BOWB', 'BOWC'] }, allowanceMm },
          { edge: { points: ['BOWC', 'BOWD'] }, allowanceMm },
          { edge: { points: ['BOWD', 'BOWA'] }, allowanceMm },
        ],
        notches: [],
        dartIntakes: [],
        dartFolds: [],
        drillHoles: [],
      }],
      points: {
        ...base.points,
        BOWA: point('back', '0', '0'),
        BOWB: point('back', '100', '100'),
        BOWC: point('back', '0', '100'),
        BOWD: point('back', '100', '0'),
      },
    } as unknown as PatternDefinition;
  }

  it('surfaces boundary self-intersection as a controlled error naming the piece, not a panic', () => {
    const pattern = bowtiePattern();
    let message: string | null = null;
    try {
      work(request(pattern));
    } catch (error) {
      message = error instanceof Error ? error.message : String(error);
    }
    expect(message).not.toBeNull();
    expect(message!).toContain('bowtie-piece');
    expect(message!).toContain('self-intersects');
    expect(message!).not.toContain('panicked');
  });

  it('rejects negative seam allowances through the wasm boundary', () => {
    let message: string | null = null;
    try {
      work(request(bowtiePattern(-5)));
    } catch (error) {
      message = error instanceof Error ? error.message : String(error);
    }
    expect(message).not.toBeNull();
    expect(message!).toMatch(/negative seam allowance|seam allowance/i);
  });
});

describe('size chart through the wasm boundary (#43)', () => {
  beforeAll(() => {
    const bytes = readFileSync('src/kernel-wasm/pattern_kernel_bg.wasm');
    initSync({ module: bytes });
  });

  it('exposes the standard size chart with complete registry-keyed entries', async () => {
    const { sizeChart } = await import('../kernel-wasm/pattern_kernel');
    const chart = JSON.parse(sizeChart()) as import('../types').SizeChart;
    expect(chart.chartVersion).toBe(1);
    expect(chart.registryVersion).toBe(1);
    expect(chart.sizes.length).toBeGreaterThanOrEqual(9);
    const size12 = chart.sizes.find((size) => size.name === '12');
    expect(size12).toBeDefined();
    // Size 12 is exactly the registry reference body (continuity with #42).
    const registry = JSON.parse(measurementRegistry()) as import('../types').MeasurementRegistry;
    for (const entry of registry.entries.filter((candidate) => candidate.bodyData)) {
      expect(size12!.measurements[entry.key], entry.key).toBe(entry.syntheticDefaultMm);
    }
    expect(size12!.measurements.sizeIndex).toBe(12);
    // Style keys are intentionally absent: style is not size.
    expect(size12!.measurements.dart).toBeUndefined();
    expect(size12!.measurements.trouserBottom).toBeUndefined();
    // Entries are complete for every registry body key.
    for (const size of chart.sizes) {
      for (const entry of registry.entries.filter((candidate) => candidate.bodyData)) {
        expect(typeof size.measurements[entry.key], `${size.name}.${entry.key}`).toBe('number');
      }
    }
  });

  it('imports measurement files through the kernel with stripping and controlled errors', async () => {
    const { importMeasurements } = await import('../kernel-wasm/pattern_kernel');
    const xml = `<?xml version="1.0"?>
<vit>
  <version>0.3.3</version>
  <notes>private notes</notes>
  <unit>cm</unit>
  <personal><family-name>Stripme</family-name><email>strip@example.invalid</email></personal>
  <body-measurements>
    <m name="waist_circ" value="68" description="private label"/>
    <m name="hip_circ" value="94"/>
    <m name="highhip_circ" value="88"/>
    <m name="waist_arc_f" value="(waist_circ/2)"/>
  </body-measurements>
</vit>`;
    const result = JSON.parse(importMeasurements(xml)) as import('../types').MeasurementImportResult;
    expect(result.valuesMm).toEqual({ waist: 680, hip: 940 });
    expect(result.unsupported.map((entry) => entry.name)).toEqual(['highhip_circ', 'waist_arc_f']);
    const serialized = JSON.stringify(result);
    for (const forbidden of ['Stripme', 'strip@example.invalid', 'private notes', 'private label']) {
      expect(serialized).not.toContain(forbidden);
    }
    // Controlled errors cross the boundary as exceptions, never panics.
    expect(() => importMeasurements('<vst><unit>cm</unit></vst>')).toThrow(/multisize/);
    expect(() => importMeasurements('not xml')).toThrow();
  });
});
