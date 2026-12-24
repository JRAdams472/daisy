import { describe, expect, it } from 'vitest';
import type { KernelPrintResult } from '../types';
import { generatePdf, tileLabel } from './pdf';

function printFixture(packed = true): KernelPrintResult {
  return {
    content: {
      primitives: [
        { kind: 'line', a: { x: 0, y: 0 }, b: { x: 100, y: 0 }, style: 'outline' },
        { kind: 'text', pos: { x: 10, y: 10 }, text: 'Fixture', sizeMm: 4 },
      ],
      boundsMm: { minX: 0, minY: 0, maxX: 100, maxY: 100 },
      pieceSpans: null,
    },
    format: 'a4',
    packed,
    page: { widthMm: 210, heightMm: 297 },
    orientation: null,
    tiles: [{ row: 0, col: 0, originXMm: 0, originYMm: 0, widthMm: 200, heightMm: 287 }],
  };
}

describe('PDF export', () => {
  it('labels tiles with letters and one-based columns', () => {
    expect(tileLabel(0, 0)).toBe('A1');
    expect(tileLabel(25, 2)).toBe('Z3');
    expect(tileLabel(26, 0)).toBe('AA1');
  });

  it('emits a true-scale PDF document from kernel print output', async () => {
    const bytes = await generatePdf(printFixture(), { fileName: 'Fixture' });
    expect(bytes.length).toBeGreaterThan(500);
    expect(new TextDecoder().decode(bytes.slice(0, 5))).toBe('%PDF-');
  });

  it('refuses unpacked or empty output with controlled errors', async () => {
    await expect(generatePdf(printFixture(false))).rejects.toThrow(/do not fit/i);
    const empty = printFixture();
    empty.content.primitives = [];
    await expect(generatePdf(empty)).rejects.toThrow(/nothing to print/i);
  });
});
