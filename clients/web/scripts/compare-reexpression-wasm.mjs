// #45 wasm bitwise evidence: evaluates pre-migration (main) and post-migration
// canonical bodice/trouser through the real wasm kernel and compares every
// evaluated point bit-for-bit.
import { readFileSync } from 'node:fs';
import { initSync, performKernelWork } from '../src/kernel-wasm/pattern_kernel.js';

const bytes = readFileSync('src/kernel-wasm/pattern_kernel_bg.wasm');
initSync({ module: bytes });

function work(pattern, measurements) {
  const response = JSON.parse(performKernelWork(JSON.stringify({
    pattern,
    evaluation: { units: 'metric', overrides: measurements, pointDeltas: {} },
    print: null,
  })));
  return response.evaluation.points;
}

let allIdentical = true;
for (const garment of ['bodice', 'trouser']) {
  const before = JSON.parse(readFileSync(`../../target/pre-migration/${garment}.json`, 'utf8'));
  const after = JSON.parse(readFileSync(`../../data/patterns/${garment}.json`, 'utf8'));
  const fixture = JSON.parse(readFileSync(`../../rust/crates/pattern-kernel/tests/fixtures/${garment}-size12-metric.json`, 'utf8'));
  const beforePoints = work(before, fixture.measurements);
  const afterPoints = work(after, fixture.measurements);
  const names = Object.keys(beforePoints).sort();
  const afterNames = Object.keys(afterPoints).sort();
  if (names.join() !== afterNames.join()) {
    console.log(`${garment}: POINT NAME SET DIFFERS`);
    allIdentical = false;
    continue;
  }
  let differing = 0;
  for (const name of names) {
    if (beforePoints[name].x !== afterPoints[name].x || beforePoints[name].y !== afterPoints[name].y) {
      differing += 1;
      if (differing <= 3) console.log(`  differs: ${name} (${beforePoints[name].x},${beforePoints[name].y}) vs (${afterPoints[name].x},${afterPoints[name].y})`);
    }
  }
  console.log(`${garment}: ${names.length} points, ${differing} differing — ${differing === 0 ? 'BITWISE IDENTICAL through wasm' : 'DIFFERS'}`);
  if (differing > 0) allIdentical = false;
}
process.exit(allIdentical ? 0 : 1);
