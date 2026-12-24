import { describe, expect, it } from 'vitest';
import type { PatternDefinition } from '../types';
import {
  activeLayerId,
  addCurve,
  addLayer,
  addPointAt,
  addSegment,
  addToDelta,
  createBlankPattern,
  deleteEntities,
  isLiteralPoint,
  moveLiteralPoint,
  renameLayer,
  setLayerVisibility,
  updateDelta,
  updatePointExpressions,
} from './editing';
import type { RenderedPattern } from '../types';
import { hitTest } from './hit';
import { snapPosition } from './snap';

function emptyRender(): RenderedPattern {
  return { parameters: {}, points: {}, segments: {}, curves: {}, pieces: [] };
}

function fixture(): PatternDefinition {
  let definition = createBlankPattern();
  const a = addPointAt(definition, { x: 0, y: 0 });
  const b = addPointAt(a.definition, { x: 100, y: 0 });
  definition = b.definition;
  const segment = addSegment(definition, a.name, b.name);
  definition = segment.definition;
  const c = addPointAt(definition, { x: 100, y: 100 });
  definition = c.definition;
  const curve = addCurve(definition, [a.name, b.name, c.name], 1);
  return curve.definition;
}

describe('schema-native editing', () => {
  it('creates points, lines, and curves with unique generated names', () => {
    const definition = fixture();
    expect(Object.keys(definition.points)).toEqual(['P1', 'P2', 'P3']);
    expect(definition.segments.S1).toMatchObject({ from: 'P1', to: 'P2' });
    expect(definition.curves.C1.through).toEqual(['P1', 'P2', 'P3']);
  });

  it('moves literal points but protects parametric points', () => {
    const definition = fixture();
    const moved = moveLiteralPoint(definition, 'P1', 5, -2);
    expect(moved.points.P1).toMatchObject({ x: '5', y: '-2' });
    const parametric = updatePointExpressions(definition, 'P1', 'waist / 2', '0');
    expect(() => moveLiteralPoint(parametric, 'P1', 1, 1)).toThrow(/parametric/i);
    expect(isLiteralPoint(definition, 'P1')).toBe(true);
    expect(isLiteralPoint(parametric, 'P1')).toBe(false);
  });

  it('cascades unattached geometry deletion and blocks piece references', () => {
    const definition = fixture();
    const deleted = deleteEntities(definition, [{ kind: 'point', name: 'P1' }]);
    expect(deleted.points.P1).toBeUndefined();
    expect(deleted.segments.S1).toBeUndefined();
    expect(deleted.curves.C1).toBeUndefined();

    const withPiece = structuredClone(definition);
    withPiece.pieces.push({
      id: 'piece', name: 'Piece', cutQuantity: 1, mirrorPair: false,
      boundary: [{ edge: { segment: 'S1' }, allowanceMm: 10 }],
      grainline: null, notches: [], dartIntakes: [], dartFolds: [], drillHoles: [],
    });
    expect(() => deleteEntities(withPiece, [{ kind: 'point', name: 'P1' }])).toThrow(/piece/i);
  });

  it('manages layer ids and visibility', () => {
    let definition = addLayer(createBlankPattern(), ' markings ');
    expect(definition.layers.map((layer) => layer.id)).toContain('markings');
    definition = setLayerVisibility(definition, 'markings', false);
    expect(definition.layers.find((layer) => layer.id === 'markings')?.visible).toBe(false);
    definition = renameLayer(definition, 'markings', 'production');
    expect(definition.layers.some((layer) => layer.id === 'production')).toBe(true);
    expect(activeLayerId(definition)).toBe('main');
  });

  it('tracks nonzero alteration deltas and removes near-zero deltas', () => {
    let deltas = addToDelta({}, 'P1', 2, 3);
    expect(deltas.P1).toEqual({ x: 2, y: 3 });
    deltas = addToDelta(deltas, 'P1', -2, -3);
    expect(deltas.P1).toBeUndefined();
    deltas = updateDelta(deltas, 'P2', { x: 1, y: 0 });
    expect(deltas.P2).toEqual({ x: 1, y: 0 });
    expect(updateDelta(deltas, 'P2', undefined).P2).toBeUndefined();
  });
});

describe('hit testing and snapping', () => {
  it('hits points before lines and curves', () => {
    const definition = fixture();
    const render = emptyRender();
    render.points = { P1: { x: 0, y: 0 }, P2: { x: 100, y: 0 }, P3: { x: 100, y: 100 } };
    render.segments.S1 = { isCurve: false, pointNames: ['P1', 'P2'], polyline: [{ x: 0, y: 0 }, { x: 100, y: 0 }], cubics: [], start: { x: 0, y: 0 }, end: { x: 100, y: 0 } };
    expect(hitTest(definition, render, { x: 0, y: 0 }, 4)).toMatchObject({ kind: 'point', name: 'P1' });
    expect(hitTest(definition, render, { x: 50, y: 1 }, 4)).toMatchObject({ kind: 'segment', name: 'S1' });
  });

  it('snaps to points before grid intersections', () => {
    const definition = fixture();
    const render = emptyRender();
    render.points.P1 = { x: 0, y: 0 };
    const pointSnap = snapPosition(definition, render, { x: 2, y: 2 }, 4, { minorMm: 1, majorMm: 10 }, true);
    expect(pointSnap).toMatchObject({ pos: { x: 0, y: 0 }, pointName: 'P1' });
    const gridSnap = snapPosition(definition, render, { x: 10.4, y: 20.4 }, 4, { minorMm: 1, majorMm: 10 }, true);
    expect(gridSnap.pos).toEqual({ x: 10, y: 20 });
    expect(gridSnap.pointName).toBeNull();
  });
});
