#!/usr/bin/env node
/** Compare native and wasm drape responses numerically within the documented tolerance. */

import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const artifactDir = process.argv[2] ?? path.join(root, 'target/drape-evidence');
const outputPath = process.argv[3] ?? path.join(artifactDir, 'native-wasm-parity.json');
// Drape positions integrate thousands of XPBD substeps; floating point
// summation order differs marginally between native and wasm builds, so the
// parity tolerance is wider than the static-mesh preview comparison but far
// below any visually or physically meaningful scale.
const tolerance = 1e-3;
// Wall-clock diagnostics and byte-count serialization details are platform
// dependent by construction.
const excludedPaths = new Set([
  'diagnostics.artifactJsonBytes',
]);

function compare(nativeValue, wasmValue, pathParts, differences, stats) {
  if (excludedPaths.has(pathParts.join('.'))) return;
  if (typeof nativeValue === 'number' && typeof wasmValue === 'number') {
    const delta = Math.abs(nativeValue - wasmValue);
    stats.numericComparisons += 1;
    stats.maxNumericDelta = Math.max(stats.maxNumericDelta, delta);
    if (!(delta <= tolerance)) {
      differences.push({ path: pathParts.join('.'), native: nativeValue, wasm: wasmValue, delta });
    }
    return;
  }
  if (Array.isArray(nativeValue) && Array.isArray(wasmValue)) {
    if (nativeValue.length !== wasmValue.length) {
      differences.push({ path: pathParts.join('.'), error: `array length ${nativeValue.length} !== ${wasmValue.length}` });
      return;
    }
    for (let index = 0; index < nativeValue.length; index += 1) {
      compare(nativeValue[index], wasmValue[index], [...pathParts, String(index)], differences, stats);
    }
    return;
  }
  if (nativeValue && wasmValue && typeof nativeValue === 'object' && typeof wasmValue === 'object') {
    const nativeKeys = Object.keys(nativeValue).sort();
    const wasmKeys = Object.keys(wasmValue).sort();
    if (JSON.stringify(nativeKeys) !== JSON.stringify(wasmKeys)) {
      differences.push({ path: pathParts.join('.'), error: 'object keys differ' });
      return;
    }
    for (const key of nativeKeys) {
      compare(nativeValue[key], wasmValue[key], [...pathParts, key], differences, stats);
    }
    return;
  }
  if (nativeValue !== wasmValue) {
    differences.push({ path: pathParts.join('.'), native: nativeValue, wasm: wasmValue });
  }
}

const results = [];
// #33: the self-collision parity stem is included when its evidence exists.
const stems = ['bodice-size12', 'bodice-large24', 'skirt-size12', 'skirt-large24'];
if (existsSync(path.join(artifactDir, 'skirt-sc50-size12-response.json'))
  && existsSync(path.join(artifactDir, 'skirt-sc50-size12-wasm-response.json'))) {
  stems.push('skirt-sc50-size12');
}
for (const stem of stems) {
  {
    const native = JSON.parse(readFileSync(path.join(artifactDir, `${stem}-response.json`), 'utf8'));
    const wasm = JSON.parse(readFileSync(path.join(artifactDir, `${stem}-wasm-response.json`), 'utf8'));
    const differences = [];
    const stats = { numericComparisons: 0, maxNumericDelta: 0 };
    compare(native, wasm, [], differences, stats);
    results.push({
      stem,
      toleranceMm: tolerance,
      numericComparisons: stats.numericComparisons,
      maxNumericDelta: stats.maxNumericDelta,
      differenceCount: differences.length,
      differences: differences.slice(0, 20),
      withinTolerance: differences.length === 0,
    });
    console.log(`${stem}: comparisons=${stats.numericComparisons} maxDelta=${stats.maxNumericDelta.toExponential(2)} differences=${differences.length}`);
  }
}

const report = {
  generatedAt: new Date().toISOString(),
  toleranceMm: tolerance,
  allWithinTolerance: results.every((entry) => entry.withinTolerance),
  results,
};
writeFileSync(outputPath, JSON.stringify(report, null, 2));
console.log(`parity report: allWithinTolerance=${report.allWithinTolerance}`);
process.exit(report.allWithinTolerance ? 0 : 1);
