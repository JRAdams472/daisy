#!/usr/bin/env node
/** Measure cloth mesh generation through the production wasm-pack boundary. */

import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { performance } from 'node:perf_hooks';
import { createHash } from 'node:crypto';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const wasmModulePath = path.join(root, 'clients/web/src/kernel-wasm/pattern_kernel.js');
const outputPath = process.argv[2] ?? path.join(root, 'target/cloth-evidence/wasm-timing.json');

const profiles = {
  bodice: {
    size12: {
      bust: 880,
      waist: 680,
      hip: 920,
      backWaistLength: 410,
      hipDepth: 206,
      armscyeDepth: 210,
      neckSize: 370,
      shoulder: 122.5,
      backWidth: 344,
      dart: 70,
      chest: 324,
      sizeIndex: 12,
      sleeveLength: 585,
      standHeight: 30,
    },
    large24: {
      bust: 1240,
      waist: 1120,
      hip: 1280,
      backWaistLength: 435,
      hipDepth: 220,
      armscyeDepth: 230,
      neckSize: 430,
      shoulder: 132.5,
      backWidth: 480,
      dart: 100,
      chest: 450,
      sizeIndex: 24,
      sleeveLength: 600,
      standHeight: 35,
    },
  },
  skirt: {
    size12: {
      waist: 680,
      hip: 960,
      hipDepth: 206,
      skirtLength: 600,
    },
    large24: {
      waist: 1120,
      hip: 1340,
      hipDepth: 220,
      skirtLength: 620,
    },
  },
};

const initModule = (await import(pathToFileURL(wasmModulePath).href)).default;
const { performClothWork } = await import(pathToFileURL(wasmModulePath).href);
const wasmBytes = readFileSync(path.join(root, 'clients/web/src/kernel-wasm/pattern_kernel_bg.wasm'));
await initModule({ module_or_path: wasmBytes });

const results = [];
for (const garment of ['bodice', 'skirt']) {
  const pattern = JSON.parse(readFileSync(path.join(root, 'data/patterns', `${garment}.json`), 'utf8'));
  for (const profile of ['size12', 'large24']) {
    const request = JSON.stringify({
      pattern,
      evaluation: {
        units: 'metric',
        overrides: profiles[garment][profile],
        pointDeltas: {},
      },
    });
    // Warm once for module/serialization setup; retain that response for parity evidence.
    const firstResponse = performClothWork(request);
    const responsePath = path.join(path.dirname(outputPath), `${garment}-${profile}-wasm-response.json`);
    writeFileSync(responsePath, firstResponse);
    const responseHash = createHash('sha256').update(firstResponse).digest('hex');
    const samples = [];
    for (let index = 0; index < 7; index += 1) {
      const start = performance.now();
      performClothWork(request);
      samples.push(performance.now() - start);
    }
    samples.sort((a, b) => a - b);
    results.push({
      garment,
      profile,
      iterations: samples.length,
      minMs: samples[0],
      meanMs: samples.reduce((sum, value) => sum + value, 0) / samples.length,
      medianMs: (samples[Math.floor((samples.length - 1) / 2)] + samples[Math.ceil((samples.length - 1) / 2)]) / 2,
      maxMs: samples[samples.length - 1],
      responseBytes: firstResponse.length,
      responseSha256: responseHash,
      responseJson: responsePath,
    });
  }
}

mkdirSync(path.dirname(outputPath), { recursive: true });
writeFileSync(outputPath, `${JSON.stringify({ target: 'wasm32/web release', results }, null, 2)}\n`);
console.log(JSON.stringify({ target: 'wasm32/web release', results }, null, 2));
