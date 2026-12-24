import type { PatternDefinition, RenderedPattern, Vec2 } from '../types';
import { dist } from './geometry';
import { GridSpacing, snapToGrid } from './grid';
import { pointVisible } from './hit';

export interface SnapResult {
  pos: Vec2;
  pointName: string | null;
  snappedToGrid: boolean;
}

/** Snap first to existing schema points, then to the active grid. */
export function snapPosition(
  definition: PatternDefinition,
  render: RenderedPattern,
  pos: Vec2,
  toleranceMm: number,
  spacing: GridSpacing,
  enabled: boolean,
): SnapResult {
  if (!enabled) return { pos, pointName: null, snappedToGrid: false };

  let closestName: string | null = null;
  let closestDist = toleranceMm;
  let closestPos: Vec2 | null = null;
  for (const [name, point] of Object.entries(render.points)) {
    if (!pointVisible(definition, name)) continue;
    const d = dist(pos, point);
    if (d <= closestDist) {
      closestDist = d;
      closestName = name;
      closestPos = point;
    }
  }
  if (closestName && closestPos) return { pos: closestPos, pointName: closestName, snappedToGrid: false };

  const snapped = { x: snapToGrid(pos.x, spacing), y: snapToGrid(pos.y, spacing) };
  if (dist(pos, snapped) <= toleranceMm * 2) return { pos: snapped, pointName: null, snappedToGrid: true };
  return { pos, pointName: null, snappedToGrid: false };
}
