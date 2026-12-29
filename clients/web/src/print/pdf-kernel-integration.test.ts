import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { beforeAll, describe, expect, it } from 'vitest';
import { PDFDocument } from 'pdf-lib';
import { initSync, performKernelWork } from '../kernel-wasm/pattern_kernel';
import type { KernelPrintResult, KernelWorkRequest, KernelWorkResponse, PageFormat, PatternDefinition } from '../types';
import { generatePdf, MM_TO_PT } from './pdf';

function skirtRequest(format: PageFormat): KernelWorkRequest {
  const pattern = JSON.parse(readFileSync('../../data/patterns/skirt.json', 'utf8')) as PatternDefinition;
  const overrides = Object.fromEntries(Object.entries(pattern.parameters)
    .filter(([, parameter]) => parameter.kind === 'body' && typeof parameter.defaultMm === 'number')
    .map(([key, parameter]) => [key, parameter.defaultMm!]));
  return {
    pattern,
    evaluation: { units: 'metric', overrides, pointDeltas: {} },
    print: { includeSeamAllowance: true, format, pack: true, printDate: null },
  };
}

function kernelPrint(request: KernelWorkRequest): KernelPrintResult {
  const response = JSON.parse(performKernelWork(JSON.stringify(request))) as KernelWorkResponse;
  if (!response.print) throw new Error('kernel print output missing');
  return response.print;
}

describe('browser PDF export from real kernel print output', () => {
  beforeAll(() => {
    initSync({ module: readFileSync('src/kernel-wasm/pattern_kernel_bg.wasm') });
  });

  it.each([
    ['a0', 841, 1189, 1],
    ['a4', 210, 297, 21],
    ['letter', 215.9, 279.4, 21],
  ] as const)('exports true-scale %s output with the expected pages', async (format, widthMm, heightMm, expectedPages) => {
    const print = kernelPrint(skirtRequest(format));
    expect(print.packed).toBe(true);
    expect(print.content.primitives.length).toBeGreaterThan(50);
    expect(print.content.pieceSpans).toHaveLength(2);
    if (format === 'a0') expect(print.orientation).toBe('portrait');
    else expect(print.tiles).toHaveLength(expectedPages);

    const bytes = await generatePdf(print, { fileName: `Daisy ${format} synthetic skirt` });
    expect(new TextDecoder().decode(bytes.slice(0, 5))).toBe('%PDF-');
    const document = await PDFDocument.load(bytes);
    expect(document.getPageCount()).toBe(expectedPages);
    for (const page of document.getPages()) {
      const size = page.getSize();
      const expectedWidth = format === 'a0' && print.orientation === 'landscape' ? heightMm : widthMm;
      const expectedHeight = format === 'a0' && print.orientation === 'landscape' ? widthMm : heightMm;
      expect(size.width).toBeCloseTo(expectedWidth * MM_TO_PT, 1);
      expect(size.height).toBeCloseTo(expectedHeight * MM_TO_PT, 1);
    }

    mkdirSync('artifacts/pdf-evidence', { recursive: true });
    writeFileSync(`artifacts/pdf-evidence/daisy-synthetic-skirt-${format}.pdf`, bytes);
  });

  it('surfaces a controlled error when kernel output cannot be packed', () => {
    const print = kernelPrint(skirtRequest('a4'));
    print.packed = false;
    return expect(generatePdf(print)).rejects.toThrow(/do not fit/i);
  });
});
