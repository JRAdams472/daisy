import type { PatternDefinition, RenderedPattern, Vec2 } from '../types';
import { dist, distToCubics, distToSegment } from './geometry';

export type EntityKind = 'point' | 'segment' | 'curve';

export interface EntityRef {
  kind: EntityKind;
  name: string;
}

export type HitResult = EntityRef & { distance: number };

export function layerVisible(definition: PatternDefinition, layerId: string): boolean {
  return definition.layers.find((layer) => layer.id === layerId)?.visible ?? true;
}

export function pointVisible(definition: PatternDefinition, name: string): boolean {
  const point = definition.points[name];
  return point ? layerVisible(definition, point.layer) : false;
}

export function segmentVisible(definition: PatternDefinition, name: string): boolean {
  const segment = definition.segments[name];
  return segment ? layerVisible(definition, segment.layer) : false;
}

export function curveVisible(definition: PatternDefinition, name: string): boolean {
  const curve = definition.curves[name];
  return curve ? layerVisible(definition, curve.layer) : false;
}

export function entityVisible(definition: PatternDefinition, ref: EntityRef): boolean {
  if (ref.kind === 'point') return pointVisible(definition, ref.name);
  if (ref.kind === 'segment') return segmentVisible(definition, ref.name);
  return curveVisible(definition, ref.name);
}

/**
 * Closest schema entity within toleranceMm. Points win ties because they are
 * the manipulation handles for everything anchored to them.
 */
export function hitTest(
  definition: PatternDefinition,
  render: RenderedPattern,
  pos: Vec2,
  toleranceMm: number,
): HitResult | null {
  let best: HitResult | null = null;
  const consider = (hit: HitResult) => {
    if (hit.distance > toleranceMm) return;
    if (!best || hit.distance < best.distance) best = hit;
    else if (best && hit.distance === best.distance && hit.kind === 'point') best = hit;
  };

  for (const [name, point] of Object.entries(render.points)) {
    if (!pointVisible(definition, name)) continue;
    consider({ kind: 'point', name, distance: dist(pos, point) });
  }
  for (const [name, edge] of Object.entries(render.segments)) {
    if (!segmentVisible(definition, name)) continue;
    consider({ kind: 'segment', name, distance: distToSegment(pos, edge.start, edge.end) });
  }
  for (const [name, edge] of Object.entries(render.curves)) {
    if (!curveVisible(definition, name)) continue;
    consider({ kind: 'curve', name, distance: distToCubics(pos, edge.cubics) });
  }
  return best;
}

export function sameEntity(a: EntityRef, b: EntityRef): boolean {
  return a.kind === b.kind && a.name === b.name;
}

export function entityLabel(ref: EntityRef): string {
  if (ref.kind === 'point') return `Point ${ref.name}`;
  if (ref.kind === 'segment') return `Line ${ref.name}`;
  return `Curve ${ref.name}`;
}
