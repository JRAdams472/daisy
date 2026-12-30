// #32 native/wasm32 swatch parity evidence (bullet 11): runs one fixed
// swatch work request through both kernel targets and compares every
// measured quantity within the documented floating-point tolerance.
import { readFileSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { initSync, performSwatchWork } from '../src/kernel-wasm/pattern_kernel.js';

const bytes = readFileSync('src/kernel-wasm/pattern_kernel_bg.wasm');
initSync({ module: bytes });

const request = JSON.stringify({
  material: null,
  materialPreset: 'stretchKnit',
  spec: { lengthMm: 150.0, widthMm: 75.0, spacingMm: 15.0, grainAngleDeg: 45.0 },
  gravityScales: [2.0, 4.0],
});

const native = JSON.parse(
  execFileSync(
    '../../target/debug/swatchnative.exe',
    [request],
    { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 },
  ),
);
const wasm = JSON.parse(performSwatchWork(request));

const TOLERANCE = 1e-9;
let worst = 0;
let comparisons = 0;
let failures = 0;

function compare(label, a, b) {
  comparisons += 1;
  const delta = Math.abs(a - b);
  const scale = Math.max(Math.abs(a), Math.abs(b), 1e-12);
  const relative = delta / scale;
  worst = Math.max(worst, relative);
  if (relative > TOLERANCE && delta > 1e-12) {
    failures += 1;
    console.log(`  differs: ${label}: native ${a} vs wasm ${b} (rel ${relative.toExponential(2)})`);
  }
}

for (const key of ['tensile', 'bending', 'settling']) {
  if (key === 'tensile') {
    for (let i = 0; i < native.tensile.points.length; i += 1) {
      compare(`tensile.strain[${i}]`, native.tensile.points[i].measuredStrain, wasm.tensile.points[i].measuredStrain);
      compare(`tensile.steps[${i}]`, native.tensile.points[i].stepsToEquilibrium, wasm.tensile.points[i].stepsToEquilibrium);
    }
  } else if (key === 'bending') {
    compare('bending.tipDeflectionMm', native.bending.tipDeflectionMm, wasm.bending.tipDeflectionMm);
    compare('bending.steps', native.bending.stepsToEquilibrium, wasm.bending.stepsToEquilibrium);
  } else {
    compare('settling.steps', native.settling.stepsToEquilibrium, wasm.settling.stepsToEquilibrium);
    compare('settling.finalVelocity', native.settling.finalMaxVelocityMmPerS, wasm.settling.finalMaxVelocityMmPerS);
  }
}

console.log(`swatch parity: ${comparisons} comparisons, ${failures} beyond tolerance, worst relative delta ${worst.toExponential(3)}`);
writeFileSync('../../target/swatch-parity.json', JSON.stringify({ comparisons, failures, worstRelativeDelta: worst, tolerance: TOLERANCE, native, wasm }, null, 2));
process.exit(failures === 0 ? 0 : 1);
