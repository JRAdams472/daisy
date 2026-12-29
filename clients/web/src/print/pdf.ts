import { PDFDocument, PDFFont, PDFPage, RGB, StandardFonts, rgb } from 'pdf-lib';
import type { KernelPrintResult, PageSpec, PrintPrimitive, PrintStyle, Tile, Vec2 } from '../types';
import { add, evalCubic, scale, sub } from '../board/geometry';

export const MM_TO_PT = 72 / 25.4;

const CALIBRATION_MM = 100;
const CALIBRATION_IN = 101.6;
const CUBIC_FLATTEN_STEPS = 12;
const CIRCLE_SIDES = 24;
const NOTCH_HALF_WIDTH_MM = 3;
const NOTCH_DEPTH_MM = 4;
const CROP_MARK_MM = 2.5;
const TEXT_OVERFLOW_TOLERANCE_MM = 10;
const A0_MARGIN_MM = 10;
const DEFAULT_MARGIN_MM = 5;
const DEFAULT_OVERLAP_MM = 10;

const BLACK = rgb(0, 0, 0);
const DARK_GRAY = rgb(0.3, 0.3, 0.3);
const GRAY = rgb(0.45, 0.45, 0.45);

interface StrokeOpts {
  color: RGB;
  thickness: number;
  dashArray?: number[];
}

const STROKES: Record<PrintStyle, StrokeOpts> = {
  outline: { color: BLACK, thickness: 0.5 },
  dash: { color: DARK_GRAY, thickness: 0.5, dashArray: [4, 3] },
  dot: { color: GRAY, thickness: 0.5, dashArray: [1, 2] },
  dashdot: { color: GRAY, thickness: 0.5, dashArray: [4, 2, 1, 2] },
  marking: { color: GRAY, thickness: 0.5 },
  label: { color: BLACK, thickness: 0.5 },
};

/**
 * Generate a true-scale browser PDF from the Rust kernel's packed print
 * layout. Packing, orientation, page dimensions, and tile coordinates are
 * kernel output; this module only draws those primitives with pdf-lib.
 */
export async function generatePdf(print: KernelPrintResult, options: { fileName?: string } = {}): Promise<Uint8Array> {
  const content = print.content;
  if (content.primitives.length === 0) throw new Error('Nothing to print: the pattern has no printable content');
  if (!print.format || !print.page) throw new Error('The kernel did not return a print page format');
  if (!print.packed) {
    const w = content.boundsMm.maxX - content.boundsMm.minX;
    const h = content.boundsMm.maxY - content.boundsMm.minY;
    throw new Error(`Pieces (${w.toFixed(1)}x${h.toFixed(1)} mm content) do not fit the requested page layout`);
  }

  const doc = await PDFDocument.create();
  if (options.fileName) doc.setTitle(options.fileName);
  const font = await doc.embedFont(StandardFonts.Helvetica);
  if (print.format === 'a0') drawA0Page(doc, font, print);
  else drawTiledPages(doc, font, print);
  return doc.save();
}

function drawA0Page(doc: PDFDocument, font: PDFFont, print: KernelPrintResult) {
  if (!print.orientation) {
    const bounds = print.content.boundsMm;
    throw new Error(
      `Content bounding box ${(bounds.maxX - bounds.minX).toFixed(1)}x${(bounds.maxY - bounds.minY).toFixed(1)} mm does not fit on A0 within ${A0_MARGIN_MM} mm margins`,
    );
  }
  const portrait = print.page;
  if (!portrait) throw new Error('The kernel did not return the A0 page size');
  const spec: PageSpec =
    print.orientation === 'portrait' ? portrait : { widthMm: portrait.heightMm, heightMm: portrait.widthMm };
  const bounds = print.content.boundsMm;
  const marginMm = A0_MARGIN_MM;
  const usableW = spec.widthMm - 2 * marginMm;
  const usableH = spec.heightMm - 2 * marginMm;
  const w = bounds.maxX - bounds.minX;
  const h = bounds.maxY - bounds.minY;
  const tile: Tile = {
    row: 0,
    col: 0,
    originXMm: bounds.minX - (usableW - w) / 2,
    originYMm: bounds.minY - (usableH - h) / 2,
    widthMm: usableW,
    heightMm: usableH,
  };
  const page = doc.addPage([spec.widthMm * MM_TO_PT, spec.heightMm * MM_TO_PT]);
  drawTileContent(page, spec, tile, marginMm, print.content.primitives, font);
}

function drawTiledPages(doc: PDFDocument, font: PDFFont, print: KernelPrintResult) {
  const spec = print.page;
  if (!spec) throw new Error('The kernel did not return the tiled page size');
  if (print.tiles.length === 0) throw new Error('The kernel did not return print tiles');
  const cols = Math.max(...print.tiles.map((tile) => tile.col)) + 1;
  const rows = Math.max(...print.tiles.map((tile) => tile.row)) + 1;

  print.tiles.forEach((tile, index) => {
    const page = doc.addPage([spec.widthMm * MM_TO_PT, spec.heightMm * MM_TO_PT]);
    drawTileContent(page, spec, tile, DEFAULT_MARGIN_MM, print.content.primitives, font);
    drawCropMarks(page, spec, tile, DEFAULT_MARGIN_MM);
    page.drawText(tileLabel(tile.row, tile.col), {
      x: (DEFAULT_MARGIN_MM + 1.5) * MM_TO_PT,
      y: pageY(spec, DEFAULT_MARGIN_MM - 1),
      size: 8,
      font,
      color: BLACK,
    });
    if (index === 0) {
      drawCalibrationSquares(page, spec, DEFAULT_MARGIN_MM, font);
      page.drawText(`${cols} x ${rows} tiles | ${DEFAULT_OVERLAP_MM} mm overlap`, {
        x: DEFAULT_MARGIN_MM * MM_TO_PT,
        y: pageY(spec, spec.heightMm - 1.5),
        size: 8,
        font,
        color: DARK_GRAY,
      });
    }
  });
}

/** Row letter (A...Z, AA...) plus 1-based column, matching the Rust kernel. */
export function tileLabel(row: number, col: number): string {
  let n = row;
  let letters = '';
  do {
    letters = String.fromCharCode(65 + (n % 26)) + letters;
    n = Math.floor(n / 26) - 1;
  } while (n >= 0);
  return `${letters}${col + 1}`;
}

function pageY(spec: PageSpec, yTop: number): number {
  return (spec.heightMm - yTop) * MM_TO_PT;
}

function clipSegment(a: Vec2, b: Vec2, rect: { minX: number; minY: number; maxX: number; maxY: number }): { a: Vec2; b: Vec2 } | null {
  const LEFT = 1;
  const RIGHT = 2;
  const TOP = 4;
  const BOTTOM = 8;
  const code = (p: Vec2) =>
    (p.x < rect.minX ? LEFT : p.x > rect.maxX ? RIGHT : 0) | (p.y < rect.minY ? TOP : p.y > rect.maxY ? BOTTOM : 0);

  let ca = code(a);
  let cb = code(b);
  let p0 = a;
  let p1 = b;
  for (let i = 0; i < 8; i++) {
    if ((ca | cb) === 0) return { a: p0, b: p1 };
    if ((ca & cb) !== 0) return null;
    const out = ca !== 0 ? ca : cb;
    const t =
      out & TOP
        ? (rect.minY - p0.y) / (p1.y - p0.y)
        : out & BOTTOM
          ? (rect.maxY - p0.y) / (p1.y - p0.y)
          : out & LEFT
            ? (rect.minX - p0.x) / (p1.x - p0.x)
            : (rect.maxX - p0.x) / (p1.x - p0.x);
    const q = { x: p0.x + t * (p1.x - p0.x), y: p0.y + t * (p1.y - p0.y) };
    if (out === ca) {
      p0 = q;
      ca = code(p0);
    } else {
      p1 = q;
      cb = code(p1);
    }
  }
  return { a: p0, b: p1 };
}

function flatten(primitive: PrintPrimitive): { a: Vec2; b: Vec2 }[] {
  switch (primitive.kind) {
    case 'line':
      return [{ a: primitive.a, b: primitive.b }];
    case 'cubics': {
      const segments: { a: Vec2; b: Vec2 }[] = [];
      for (const cubic of primitive.segments) {
        let previous = cubic.p0;
        for (let i = 1; i <= CUBIC_FLATTEN_STEPS; i++) {
          const q = evalCubic(cubic, i / CUBIC_FLATTEN_STEPS);
          segments.push({ a: previous, b: q });
          previous = q;
        }
      }
      return segments;
    }
    case 'circle': {
      const segments: { a: Vec2; b: Vec2 }[] = [];
      for (let i = 0; i < CIRCLE_SIDES; i++) {
        const a0 = (i / CIRCLE_SIDES) * Math.PI * 2;
        const a1 = ((i + 1) / CIRCLE_SIDES) * Math.PI * 2;
        segments.push({
          a: { x: primitive.center.x + Math.cos(a0) * primitive.radiusMm, y: primitive.center.y + Math.sin(a0) * primitive.radiusMm },
          b: { x: primitive.center.x + Math.cos(a1) * primitive.radiusMm, y: primitive.center.y + Math.sin(a1) * primitive.radiusMm },
        });
      }
      return segments;
    }
    case 'vnotch': {
      // Per-notch geometry resolved kernel-side (schema doc section 9.1);
      // the constants remain only as a fallback for pre-vNext data.
      const depth = primitive.depthMm ?? NOTCH_DEPTH_MM;
      const halfWidth = (primitive.widthMm ?? NOTCH_HALF_WIDTH_MM * 2) / 2;
      const apex = add(primitive.tip, scale(primitive.inward, depth));
      return [
        { a: sub(primitive.tip, scale(primitive.tangent, halfWidth)), b: apex },
        { a: apex, b: add(primitive.tip, scale(primitive.tangent, halfWidth)) },
      ];
    }
    case 'text':
      return [];
  }
}

function drawTileContent(
  page: PDFPage,
  spec: PageSpec,
  tile: Tile,
  marginMm: number,
  primitives: PrintPrimitive[],
  font: PDFFont,
) {
  const rect = {
    minX: tile.originXMm,
    minY: tile.originYMm,
    maxX: tile.originXMm + tile.widthMm,
    maxY: tile.originYMm + tile.heightMm,
  };
  const toPage = (world: Vec2) => ({
    x: (world.x - tile.originXMm + marginMm) * MM_TO_PT,
    y: pageY(spec, world.y - tile.originYMm + marginMm),
  });

  for (const primitive of primitives) {
    if (primitive.kind === 'text') {
      if (
        primitive.pos.x < rect.minX - TEXT_OVERFLOW_TOLERANCE_MM ||
        primitive.pos.x > rect.maxX + TEXT_OVERFLOW_TOLERANCE_MM ||
        primitive.pos.y < rect.minY - TEXT_OVERFLOW_TOLERANCE_MM ||
        primitive.pos.y > rect.maxY + TEXT_OVERFLOW_TOLERANCE_MM
      ) {
        continue;
      }
      const start = toPage(primitive.pos);
      page.drawText(primitive.text, {
        x: start.x,
        y: start.y,
        size: primitive.sizeMm * MM_TO_PT,
        font,
        color: BLACK,
      });
      continue;
    }
    const stroke = STROKES[primitive.style];
    for (const segment of flatten(primitive)) {
      const clipped = clipSegment(segment.a, segment.b, rect);
      if (!clipped) continue;
      page.drawLine({
        start: toPage(clipped.a),
        end: toPage(clipped.b),
        thickness: stroke.thickness,
        color: stroke.color,
        dashArray: stroke.dashArray,
      });
    }
  }
}

function drawCropMarks(page: PDFPage, spec: PageSpec, tile: Tile, marginMm: number) {
  const corners = [
    { x: marginMm, yTop: marginMm },
    { x: marginMm + tile.widthMm, yTop: marginMm },
    { x: marginMm, yTop: marginMm + tile.heightMm },
    { x: marginMm + tile.widthMm, yTop: marginMm + tile.heightMm },
  ];
  for (const corner of corners) {
    for (const [a, b] of [
      [
        { x: corner.x - CROP_MARK_MM, yTop: corner.yTop },
        { x: corner.x + CROP_MARK_MM, yTop: corner.yTop },
      ],
      [
        { x: corner.x, yTop: corner.yTop - CROP_MARK_MM },
        { x: corner.x, yTop: corner.yTop + CROP_MARK_MM },
      ],
    ] as const) {
      page.drawLine({
        start: { x: a.x * MM_TO_PT, y: pageY(spec, a.yTop) },
        end: { x: b.x * MM_TO_PT, y: pageY(spec, b.yTop) },
        thickness: 0.4,
        color: BLACK,
      });
    }
  }
}

function drawCalibrationSquares(page: PDFPage, spec: PageSpec, marginMm: number, font: PDFFont) {
  const label = (text: string, centerXMm: number, yTopBaseline: number) => {
    const size = 7;
    const width = font.widthOfTextAtSize(text, size);
    page.drawText(text, { x: centerXMm * MM_TO_PT - width / 2, y: pageY(spec, yTopBaseline), size, font, color: DARK_GRAY });
  };
  const square = (leftMm: number, topMm: number, sizeMm: number, text: string) => {
    page.drawRectangle({
      x: leftMm * MM_TO_PT,
      y: pageY(spec, topMm + sizeMm),
      width: sizeMm * MM_TO_PT,
      height: sizeMm * MM_TO_PT,
      borderColor: BLACK,
      borderWidth: 0.5,
    });
    label(text, leftMm + sizeMm / 2, topMm + sizeMm + 3.5);
  };

  const contentW = spec.widthMm - 2 * marginMm;
  const contentH = spec.heightMm - 2 * marginMm;
  const left = marginMm + 14;
  const top = marginMm + 9;
  const stackedTop2 = top + CALIBRATION_MM + 10;
  const fitsStacked = stackedTop2 + CALIBRATION_IN + 6 <= contentH + marginMm;
  const fitsSideBySide = left + CALIBRATION_MM + 8 + CALIBRATION_IN <= marginMm + contentW;
  if (top + CALIBRATION_MM + 6 > marginMm + contentH) return;
  square(left, top, CALIBRATION_MM, '100 mm');
  if (fitsStacked) square(left, stackedTop2, CALIBRATION_IN, '4 in');
  else if (fitsSideBySide) square(left + CALIBRATION_MM + 8, top, CALIBRATION_IN, '4 in');
}
