#!/usr/bin/env node
/** Compare native and wasm kernel work responses numerically within a documented tolerance. */

import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const artifactDir = process.argv[2] ?? path.join(root, 'target/preview-evidence');
const outputPath = process.argv[3] ?? path.join(artifactDir, 'native-wasm-parity.json');
const tolerance = 1e-6;
const excludedDiagnosticPaths = ['diagnostics.artifactJsonBytes'];

function compare(actual, expected, pathParts, differences, stats) {
  // artifactJsonBytes is a diagnostic about serde's shortest-round-trip text
  // length, not mesh topology. Native and wasm floats may differ slightly
  // inside the documented tolerance and therefore serialize with different
  // digit counts even when every compared geometric value agrees.
  if (excludedDiagnosticPaths.includes(pathParts.join('.'))) {
    return;
  }
  if (typeof actual === 'number' && typeof expected === 'number') {
    const delta = Math.abs(actual - expected);
    stats.numericComparisons += 1;
    stats.maxNumericDelta = Math.max(stats.maxNumericDelta, delta);
    if (!(delta <= tolerance)) {
      differences.push({ path: pathParts.join('.'), native: actual, wasm: expected, delta });
    }
    return;
  }
  if (Array.isArray(actual) && Array.isArray(expected)) {
    if (actual.length !== expected.length) {
      differences.push({ path: pathParts.join('.'), error: `array length ${actual.length} !== ${expected.length}` });
      return;
    }
    for (let index = 0; index < actual.length; index += 1) {
      compare(actual[index], expected[index], [...pathParts, String(index)], differences, stats);
    }
    return;
  }
  if (actual && expected && typeof actual === 'object' && typeof expected === 'object') {
    const actualKeys = Object.keys(actual).sort();
    const expectedKeys = Object.keys(expected).sort();
    if (JSON.stringify(actualKeys) !== JSON.stringify(expectedKeys)) {
      differences.push({ path: pathParts.join('.'), error: 'object keys differ' });
      return;
    }
    for (const key of actualKeys) {
      compare(actual[key], expected[key], [...pathParts, key], differences, stats);
    }
    return;
  }
  if (actual !== expected) {
    differences.push({ path: pathParts.join('.'), native: actual, wasm: expected });
  }
}

const results = [];
for (const garment of ['bodice', 'skirt']) {
  for (const profile of ['size12', 'large24']) {
    const stem = `${garment}-${profile}`;
    const native = JSON.parse(readFileSync(path.join(artifactDir, `${stem}-response.json`), 'utf8'));
    const wasm = JSON.parse(readFileSync(path.join(artifactDir, `${stem}-wasm-response.json`), 'utf8'));
    const differences = [];
    const stats = { numericComparisons: 0, maxNumericDelta: 0 };
    compare(native, wasm, [], differences, stats);
    results.push({
      garment,
      profile,
      toleranceMm: tolerance,
      numericComparisons: stats.numericComparisons,
      maxNumericDelta: stats.maxNumericDelta,
      differenceCount: differences.length,
      differences: differences.slice(0, 20),
      withinTolerance: differences.length === 0,
    });
  }
}

const report = {
  toleranceMm: tolerance,
  excludedDiagnosticPaths,
  withinTolerance: results.every((result) => result.withinTolerance),
  results,
};
mkdirSync(path.dirname(outputPath), { recursive: true });
writeFileSync(outputPath, `${JSON.stringify(report, null, 2)}\n`);
console.log(JSON.stringify(report, null, 2));
if (!report.withinTolerance) {
  process.exitCode = 1;
}
