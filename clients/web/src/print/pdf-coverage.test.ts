import { describe, expect, it } from 'vitest';
import type { KernelPrintResult, PrintPrimitive } from '../types';
import { generatePdf } from './pdf';

const primitives: PrintPrimitive[] = [
  { kind: 'line', a: { x: -20, y: 0 }, b: { x: 160, y: 80 }, style: 'outline' },
  { kind: 'cubics', segments: [{ p0: { x: 0, y: 0 }, c1: { x: 40, y: 20 }, c2: { x: 80, y: 20 }, p3: { x: 120, y: 0 } }], style: 'dash' },
  { kind: 'circle', center: { x: 50, y: 50 }, radiusMm: 4, style: 'marking' },
  { kind: 'vnotch', tip: { x: 80, y: 10 }, tangent: { x: 1, y: 0 }, inward: { x: 0, y: 1 }, depthMm: 4, widthMm: 6, style: 'outline' },
  { kind: 'text', pos: { x: 20, y: 30 }, text: 'Fixture piece', sizeMm: 4 },
];

describe('PDF primitive and page rendering', () => {
  it('draws every primitive kind across tiled pages', async () => {
    const print: KernelPrintResult = {
      content: { primitives, boundsMm: { minX: -20, minY: 0, maxX: 500, maxY: 500 }, pieceSpans: null },
      format: 'a4', packed: true, page: { widthMm: 210, heightMm: 297 }, orientation: null,
      tiles: [
        { row: 0, col: 0, originXMm: -20, originYMm: 0, widthMm: 200, heightMm: 287 },
        { row: 0, col: 1, originXMm: 170, originYMm: 0, widthMm: 200, heightMm: 287 },
        { row: 1, col: 0, originXMm: -20, originYMm: 277, widthMm: 200, heightMm: 287 },
      ],
    };
    const bytes = await generatePdf(print);
    expect(new TextDecoder().decode(bytes.slice(0, 5))).toBe('%PDF-');
  });

  it('draws landscape A0 output when the kernel chooses orientation', async () => {
    const print: KernelPrintResult = {
      content: { primitives, boundsMm: { minX: 0, minY: 0, maxX: 700, maxY: 500 }, pieceSpans: null },
      format: 'a0', packed: true, page: { widthMm: 841, heightMm: 1189 }, orientation: 'landscape', tiles: [],
    };
    const bytes = await generatePdf(print);
    expect(bytes.length).toBeGreaterThan(500);
  });

  it('rejects missing A0 orientation as a controlled scale error', async () => {
    const print: KernelPrintResult = {
      content: { primitives, boundsMm: { minX: 0, minY: 0, maxX: 700, maxY: 500 }, pieceSpans: null },
      format: 'a0', packed: true, page: { widthMm: 841, heightMm: 1189 }, orientation: null, tiles: [],
    };
    await expect(generatePdf(print)).rejects.toThrow(/does not fit on A0/i);
  });
});
