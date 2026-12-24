import type { UnitSystem } from '../types';

export interface GridSpacing {
  minorMm: number;
  majorMm: number;
}

const MM_PER_INCH = 25.4;
const inch = (n: number) => n * MM_PER_INCH;

const METRIC_LADDER: [number, number][] = [
  [1, 10], [2, 10], [5, 50], [10, 50], [20, 100],
  [50, 250], [100, 500], [200, 1000], [500, 2500], [1000, 5000],
];
const IMPERIAL_LADDER: [number, number][] = [
  [inch(1 / 16), inch(1 / 2)], [inch(1 / 8), inch(1)], [inch(1 / 4), inch(1)],
  [inch(1 / 2), inch(2)], [inch(1), inch(4)], [inch(2), inch(12)],
  [inch(4), inch(12)], [inch(6), inch(36)], [inch(12), inch(36)],
];

const MIN_MINOR_PX = 10;
const MAX_MINOR_PX = 80;

export function chooseGridSpacing(mmPerPixel: number, system: UnitSystem): GridSpacing {
  const ladder = system === 'metric' ? METRIC_LADDER : IMPERIAL_LADDER;
  for (const [minorMm, majorMm] of ladder) {
    const minorPx = minorMm / mmPerPixel;
    if (minorPx >= MIN_MINOR_PX && minorPx <= MAX_MINOR_PX * 2) return { minorMm, majorMm };
  }
  const last = ladder[ladder.length - 1];
  return { minorMm: last[0], majorMm: last[1] };
}

export function snapToGrid(valueMm: number, spacing: GridSpacing): number {
  return Math.round(valueMm / spacing.minorMm) * spacing.minorMm;
}
