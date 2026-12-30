#!/usr/bin/env node
/** Drive the wasm kernel drape work for parity evidence: reads native request
 * JSON, performs the same batched work through performDrapeWork, and writes
 * the wasm response JSON for comparison. */

import { existsSync, readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';


const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const artifactDir = process.argv[2] ?? path.join(root, 'target/drape-evidence');
mkdirSync(artifactDir, { recursive: true });
const wasmModulePath = path.join(root, 'clients/web/src/kernel-wasm/pattern_kernel.js');
const { pathToFileURL } = await import('node:url');
const initModule = (await import(pathToFileURL(wasmModulePath).href)).default;
const { performDrapeWork } = await import(pathToFileURL(wasmModulePath).href);
const wasmBytes = readFileSync(path.join(root, 'clients/web/src/kernel-wasm/pattern_kernel_bg.wasm'));
await initModule({ module_or_path: wasmBytes });

const results = [];
const stems = ['bodice-size12', 'bodice-large24', 'skirt-size12', 'skirt-large24'];
// #33: the self-collision parity stem is included when its native evidence
// exists (emitted by the nightly-tier self-collision fixture test).
if (existsSync(path.join(artifactDir, 'skirt-sc50-size12-request.json'))) {
  // First: the #33 evidence is the long pole; legacy stems follow as
  // regression confirmation.
  stems.unshift('skirt-sc50-size12');
}
for (const stem of stems) {
  {
    const requestPath = path.join(artifactDir, `${stem}-request.json`);
    const request = JSON.parse(readFileSync(requestPath, 'utf8'));
    const start = Date.now();
    let resume = null;
    let finalResponse = null;
    let batches = 0;
    for (;;) {
      const call = { ...request, ...(resume ? { resume } : {}) };
      const response = JSON.parse(performDrapeWork(JSON.stringify(call)));
      batches += 1;
      if (response.status !== 'in-progress') {
        finalResponse = response;
        break;
      }
      resume = response.state;
      if (Date.now() - start > 10 * 60 * 1000) {
        throw new Error(`${stem} exceeded the 10 minute budget in wasm`);
      }
    }
    const wallSeconds = (Date.now() - start) / 1000;
    writeFileSync(
      path.join(artifactDir, `${stem}-wasm-response.json`),
      JSON.stringify(finalResponse),
    );
    results.push({
      stem,
      status: finalResponse.status,
      steps: finalResponse.state.stepIndex,
      batches,
      wallSeconds: Math.round(wallSeconds * 10) / 10,
    });
    console.log(`wasm ${stem}: ${finalResponse.status} steps=${finalResponse.state.stepIndex} wall=${wallSeconds.toFixed(1)}s`);
  }
}
writeFileSync(path.join(artifactDir, 'wasm-run-summary.json'), JSON.stringify(results, null, 2));
