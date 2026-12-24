import type { EdgeRef, PatternDefinition, Vec2 } from '../types';
import type { EntityRef } from './hit';

export const POINT_DELTA_EPSILON_MM = 0.01;

export function cloneDefinition(definition: PatternDefinition): PatternDefinition {
  return structuredClone(definition);
}

export function createBlankPattern(name = 'Untitled pattern'): PatternDefinition {
  return {
    schemaVersion: 1,
    meta: { name, tags: [] },
    parameters: {},
    layers: [{ id: 'main', visible: true }],
    points: {},
    segments: {},
    curves: {},
    pieces: [],
    ops: [],
  };
}

function allEntityNames(definition: PatternDefinition): Set<string> {
  return new Set([
    ...Object.keys(definition.points),
    ...Object.keys(definition.segments),
    ...Object.keys(definition.curves),
  ]);
}

export function nextEntityName(definition: PatternDefinition, prefix: string): string {
  const used = allEntityNames(definition);
  for (let index = 1; index < 10000; index++) {
    const name = `${prefix}${index}`;
    if (!used.has(name)) return name;
  }
  throw new Error('Could not allocate a new entity name');
}

function mmExpression(mm: number): string {
  if (!Number.isFinite(mm)) throw new Error('Point coordinates must be finite');
  return Number(mm.toFixed(4)).toString();
}

export function isLiteralNumberExpression(expr: string): boolean {
  return /^[+-]?(?:\d+(?:\.\d+)?|\.\d+)$/.test(expr.trim());
}

export function isLiteralPoint(definition: PatternDefinition, name: string): boolean {
  const point = definition.points[name];
  return !!point && isLiteralNumberExpression(point.x) && isLiteralNumberExpression(point.y);
}

export function activeLayerId(definition: PatternDefinition): string {
  return (definition.layers.find((layer) => layer.id.trim().toLowerCase() !== 'construction') ?? definition.layers[0])?.id ?? 'main';
}

export function addPointAt(
  definition: PatternDefinition,
  pos: Vec2,
  layerId = activeLayerId(definition),
): { definition: PatternDefinition; name: string } {
  const next = cloneDefinition(definition);
  if (!next.layers.some((layer) => layer.id === layerId)) throw new Error(`Unknown layer: ${layerId}`);
  const name = nextEntityName(next, 'P');
  next.points[name] = {
    layer: layerId,
    x: mmExpression(pos.x),
    y: mmExpression(pos.y),
    roles: [],
  };
  return { definition: next, name };
}

export function addSegment(
  definition: PatternDefinition,
  from: string,
  to: string,
  layerId = activeLayerId(definition),
): { definition: PatternDefinition; name: string } {
  if (!definition.points[from] || !definition.points[to]) throw new Error('A line needs two existing points');
  if (from === to) throw new Error('A line needs two distinct points');
  const next = cloneDefinition(definition);
  const name = nextEntityName(next, 'S');
  next.segments[name] = { layer: layerId, from, to, roles: [] };
  return { definition: next, name };
}

export function addCurve(
  definition: PatternDefinition,
  through: string[],
  tension: number,
  layerId = activeLayerId(definition),
): { definition: PatternDefinition; name: string } {
  if (through.length < 2) throw new Error('A curve needs at least two points');
  if (!Number.isFinite(tension) || tension < 0 || tension > 1) throw new Error('Curve tension must be between 0 and 1');
  if (through.some((name) => !definition.points[name])) throw new Error('Every curve through-point must exist');
  const next = cloneDefinition(definition);
  const name = nextEntityName(next, 'C');
  next.curves[name] = { layer: layerId, tension, through: [...through], roles: [] };
  return { definition: next, name };
}

export function moveLiteralPoint(definition: PatternDefinition, name: string, dxMm: number, dyMm: number): PatternDefinition {
  const point = definition.points[name];
  if (!point) throw new Error(`Unknown point: ${name}`);
  if (!isLiteralPoint(definition, name)) {
    throw new Error('This point is parametric. Use alteration mode to move it as a fitting delta.');
  }
  const next = cloneDefinition(definition);
  const target = next.points[name];
  target.x = mmExpression(parseFloat(point.x) + dxMm);
  target.y = mmExpression(parseFloat(point.y) + dyMm);
  return next;
}

export function updatePointExpressions(
  definition: PatternDefinition,
  name: string,
  x: string,
  y: string,
): PatternDefinition {
  if (!definition.points[name]) throw new Error(`Unknown point: ${name}`);
  if (!x.trim() || !y.trim()) throw new Error('Point expressions cannot be empty');
  const next = cloneDefinition(definition);
  next.points[name].x = x;
  next.points[name].y = y;
  return next;
}

export function renamePattern(definition: PatternDefinition, name: string): PatternDefinition {
  if (!name.trim()) throw new Error('Pattern name cannot be empty');
  const next = cloneDefinition(definition);
  next.meta.name = name.trim();
  return next;
}

export function toggleLayer(definition: PatternDefinition, layerId: string): PatternDefinition {
  const next = cloneDefinition(definition);
  const layer = next.layers.find((candidate) => candidate.id === layerId);
  if (!layer) throw new Error(`Unknown layer: ${layerId}`);
  layer.visible = !(layer.visible ?? true);
  return next;
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function expressionReferencesPoint(expression: string, pointName: string): boolean {
  return new RegExp(`point\\(\\s*"${escapeRegExp(pointName)}"`).test(expression);
}

function expressionReferencesEdge(expression: string, edgeName: string): boolean {
  return new RegExp(`len\\(\\s*"${escapeRegExp(edgeName)}"`).test(expression);
}

function edgeRefEntities(edge: EdgeRef): EntityRef[] {
  if ('segment' in edge) return [{ kind: 'segment', name: edge.segment }];
  if ('curve' in edge) return [{ kind: 'curve', name: edge.curve }];
  return edge.points.map((name) => ({ kind: 'point' as const, name }));
}

function keyOf(ref: EntityRef): string {
  return `${ref.kind}:${ref.name}`;
}

function assertPiecesDoNotReference(definition: PatternDefinition, refs: Set<string>) {
  for (const piece of definition.pieces) {
    const pieceRefs: EntityRef[] = [];
    for (const boundary of piece.boundary) pieceRefs.push(...edgeRefEntities(boundary.edge));
    for (const notch of piece.notches ?? []) pieceRefs.push({ kind: 'point', name: notch.point });
    for (const hole of piece.drillHoles ?? []) pieceRefs.push({ kind: 'point', name: hole.center });
    if (piece.grainline) {
      pieceRefs.push({ kind: 'point', name: piece.grainline.from }, { kind: 'point', name: piece.grainline.to });
    }
    for (const dart of [...(piece.dartIntakes ?? []), ...(piece.dartFolds ?? [])]) {
      pieceRefs.push({ kind: 'segment', name: dart });
    }
    const blocked = pieceRefs.find((ref) => refs.has(keyOf(ref)));
    if (blocked) {
      throw new Error(
        `Cannot delete ${blocked.name}: piece "${piece.name}" references it. Remove the piece reference first.`,
      );
    }
  }
}

function assertExpressionsDoNotReference(definition: PatternDefinition, refs: EntityRef[]) {
  const pointNames = new Set(refs.filter((ref) => ref.kind === 'point').map((ref) => ref.name));
  const edgeNames = new Set(refs.filter((ref) => ref.kind !== 'point').map((ref) => ref.name));
  const expressions: Array<{ owner: string; expression: string }> = [];
  for (const [name, parameter] of Object.entries(definition.parameters)) {
    if (parameter.expr) expressions.push({ owner: `parameter ${name}`, expression: parameter.expr });
  }
  for (const [name, point] of Object.entries(definition.points)) {
    if (pointNames.has(name)) continue;
    expressions.push({ owner: `point ${name}`, expression: point.x }, { owner: `point ${name}`, expression: point.y });
  }
  for (const pointName of pointNames) {
    const dependent = expressions.find((candidate) => expressionReferencesPoint(candidate.expression, pointName));
    if (dependent) throw new Error(`Cannot delete ${pointName}: ${dependent.owner} references it in an expression`);
  }
  for (const edgeName of edgeNames) {
    const dependent = expressions.find((candidate) => expressionReferencesEdge(candidate.expression, edgeName));
    if (dependent) throw new Error(`Cannot delete ${edgeName}: ${dependent.owner} measures it in an expression`);
  }
}

/**
 * Delete schema entities without leaving dangling references. Deleting a point
 * cascades to unattached lines/curves that use it; references from pieces or
 * expressions are blocked with a controlled error so the user can choose an
 * explicit edit instead of silently corrupting the definition.
 */
export function deleteEntities(definition: PatternDefinition, requested: EntityRef[]): PatternDefinition {
  const refs = new Map<string, EntityRef>();
  for (const ref of requested) {
    if (ref.kind === 'point' && !definition.points[ref.name]) throw new Error(`Unknown point: ${ref.name}`);
    if (ref.kind === 'segment' && !definition.segments[ref.name]) throw new Error(`Unknown line: ${ref.name}`);
    if (ref.kind === 'curve' && !definition.curves[ref.name]) throw new Error(`Unknown curve: ${ref.name}`);
    refs.set(keyOf(ref), ref);
  }

  for (const ref of [...refs.values()]) {
    if (ref.kind !== 'point') continue;
    for (const [name, segment] of Object.entries(definition.segments)) {
      if (segment.from === ref.name || segment.to === ref.name) refs.set(`segment:${name}`, { kind: 'segment', name });
    }
    for (const [name, curve] of Object.entries(definition.curves)) {
      if (curve.through.includes(ref.name)) refs.set(`curve:${name}`, { kind: 'curve', name });
    }
  }

  const refList = [...refs.values()];
  const refKeys = new Set(refList.map(keyOf));
  assertPiecesDoNotReference(definition, refKeys);
  assertExpressionsDoNotReference(definition, refList);

  const next = cloneDefinition(definition);
  for (const ref of refList) {
    if (ref.kind === 'point') delete next.points[ref.name];
    else if (ref.kind === 'segment') delete next.segments[ref.name];
    else delete next.curves[ref.name];
  }
  return next;
}

export function isZeroDelta(delta: Vec2): boolean {
  return Math.abs(delta.x) < POINT_DELTA_EPSILON_MM && Math.abs(delta.y) < POINT_DELTA_EPSILON_MM;
}

export function updateDelta(deltas: Record<string, Vec2>, point: string, delta: Vec2 | undefined): Record<string, Vec2> {
  const next = { ...deltas };
  if (!delta || isZeroDelta(delta)) delete next[point];
  else next[point] = { x: delta.x, y: delta.y };
  return next;
}

export function addToDelta(deltas: Record<string, Vec2>, point: string, dx: number, dy: number): Record<string, Vec2> {
  const current = deltas[point] ?? { x: 0, y: 0 };
  return updateDelta(deltas, point, { x: current.x + dx, y: current.y + dy });
}

export function ensurePointAt(
  definition: PatternDefinition,
  pos: Vec2,
  existingName: string | null,
  layerId = activeLayerId(definition),
): { definition: PatternDefinition; name: string } {
  if (existingName) {
    if (!definition.points[existingName]) throw new Error(`Unknown point: ${existingName}`);
    return { definition, name: existingName };
  }
  return addPointAt(definition, pos, layerId);
}

export function addLayer(definition: PatternDefinition, layerId: string): PatternDefinition {
  const id = layerId.trim();
  if (!id) throw new Error('Layer name cannot be empty');
  if (definition.layers.some((layer) => layer.id === id)) throw new Error(`Layer already exists: ${id}`);
  const next = cloneDefinition(definition);
  next.layers.push({ id, visible: true });
  return next;
}

export function setLayerVisibility(definition: PatternDefinition, layerId: string, visible: boolean): PatternDefinition {
  const next = cloneDefinition(definition);
  const layer = next.layers.find((candidate) => candidate.id === layerId);
  if (!layer) throw new Error(`Unknown layer: ${layerId}`);
  layer.visible = visible;
  return next;
}

export function renameLayer(definition: PatternDefinition, layerId: string, nextIdInput: string): PatternDefinition {
  const nextId = nextIdInput.trim();
  if (!nextId) throw new Error('Layer name cannot be empty');
  if (nextId === layerId) return definition;
  if (!definition.layers.some((layer) => layer.id === layerId)) throw new Error(`Unknown layer: ${layerId}`);
  if (definition.layers.some((layer) => layer.id === nextId)) throw new Error(`Layer already exists: ${nextId}`);
  const next = cloneDefinition(definition);
  for (const layer of next.layers) if (layer.id === layerId) layer.id = nextId;
  for (const point of Object.values(next.points)) if (point.layer === layerId) point.layer = nextId;
  for (const segment of Object.values(next.segments)) if (segment.layer === layerId) segment.layer = nextId;
  for (const curve of Object.values(next.curves)) if (curve.layer === layerId) curve.layer = nextId;
  return next;
}
