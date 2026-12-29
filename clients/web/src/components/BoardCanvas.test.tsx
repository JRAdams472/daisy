import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { BoardCanvas, pieceVisible } from './BoardCanvas';
import type { PatternDefinition, RenderedPattern } from '../types';
import type { WorkbenchSnapshot } from '../app/state';

function definitionWithPoint(x = '100', y = '100'): PatternDefinition {
  return {
    schemaVersion: 1,
    meta: { name: 'Fixture', tags: [] },
    parameters: {},
    layers: [{ id: 'main', visible: true }],
    points: { P1: { layer: 'main', x, y, roles: [] } },
    segments: {},
    curves: {},
    pieces: [],
    ops: [],
  };
}

function renderFor(definition: PatternDefinition): RenderedPattern {
  const points: RenderedPattern['points'] = {};
  for (const [name, point] of Object.entries(definition.points)) {
    const numericX = Number(point.x);
    const numericY = Number(point.y);
    points[name] = { x: Number.isFinite(numericX) ? numericX : 100, y: Number.isFinite(numericY) ? numericY : 100 };
  }
  return { parameters: {}, points, segments: {}, curves: {}, pieces: [] };
}

function harness(definition: PatternDefinition, overrides: Partial<Parameters<typeof BoardCanvas>[0]> = {}) {
  const snapshot: WorkbenchSnapshot = { definition, pointDeltas: {} };
  const props: Parameters<typeof BoardCanvas>[0] = {
    snapshot,
    render: renderFor(definition),
    camera: { originX: 0, originY: 0, scale: 1 },
    units: 'metric',
    tool: 'select',
    snapEnabled: true,
    showAnnotations: true,
    alterationMode: false,
    showSeamAllowance: true,
    selection: [],
    activeLayer: 'main',
    onCameraChange: vi.fn(),
    onPreview: vi.fn(),
    onCommit: vi.fn(),
    onSelectionChange: vi.fn(),
    onDeleteSelection: vi.fn(),
    onEditError: vi.fn(),
    ...overrides,
  };
  render(<BoardCanvas {...props} />);
  return { props, canvas: screen.getByLabelText('Drafting board') };
}

describe('BoardCanvas interactions', () => {
  it('creates an undoable schema line from two snapped clicks', () => {
    const definition = definitionWithPoint();
    definition.points = {};
    const { props, canvas } = harness(definition, { tool: 'line' });
    fireEvent.pointerDown(canvas, { clientX: 130, clientY: 130, pointerId: 1, button: 0 });
    fireEvent.pointerDown(canvas, { clientX: 230, clientY: 130, pointerId: 1, button: 0 });
    expect(props.onCommit).toHaveBeenCalledOnce();
    const next = vi.mocked(props.onCommit).mock.calls[0][0];
    expect(next.definition.points.P1).toMatchObject({ x: '100', y: '100' });
    expect(next.definition.points.P2).toMatchObject({ x: '200', y: '100' });
    expect(next.definition.segments.S1).toMatchObject({ from: 'P1', to: 'P2', layer: 'main' });
  });

  it('drags a literal point and commits the total movement once', () => {
    const definition = definitionWithPoint();
    const { props, canvas } = harness(definition);
    fireEvent.pointerDown(canvas, { clientX: 130, clientY: 130, pointerId: 1, button: 0 });
    fireEvent.pointerMove(canvas, { clientX: 150, clientY: 145, pointerId: 1 });
    fireEvent.pointerUp(canvas, { clientX: 150, clientY: 145, pointerId: 1 });
    expect(props.onSelectionChange).toHaveBeenCalledWith([{ kind: 'point', name: 'P1' }]);
    expect(props.onPreview).toHaveBeenCalled();
    expect(props.onCommit).toHaveBeenCalledOnce();
    const next = vi.mocked(props.onCommit).mock.calls[0][0];
    expect(next.definition.points.P1).toMatchObject({ x: '120', y: '115' });
  });

  it('moves parametric points as alteration deltas only in alteration mode', () => {
    const definition = definitionWithPoint('waist / 2', 'hip / 2');
    const { props, canvas } = harness(definition, { alterationMode: true });
    fireEvent.pointerDown(canvas, { clientX: 130, clientY: 130, pointerId: 1, button: 0 });
    fireEvent.pointerMove(canvas, { clientX: 140, clientY: 145, pointerId: 1 });
    fireEvent.pointerUp(canvas, { clientX: 140, clientY: 145, pointerId: 1 });
    const next = vi.mocked(props.onCommit).mock.calls[0][0];
    expect(next.definition.points.P1.x).toBe('waist / 2');
    expect(next.pointDeltas.P1).toEqual({ x: 10, y: 15 });
  });


  it('creates a multi-point curve with Enter and cancels pending input with Escape', () => {
    const definition = definitionWithPoint();
    definition.points = {};
    const { props, canvas } = harness(definition, { tool: 'curve' });
    fireEvent.pointerDown(canvas, { clientX: 130, clientY: 130, pointerId: 1, button: 0 });
    fireEvent.pointerDown(canvas, { clientX: 180, clientY: 140, pointerId: 1, button: 0 });
    fireEvent.pointerDown(canvas, { clientX: 230, clientY: 130, pointerId: 1, button: 0 });
    fireEvent.keyDown(window, { key: 'Enter' });
    expect(props.onCommit).toHaveBeenCalledOnce();
    const next = vi.mocked(props.onCommit).mock.calls[0][0];
    expect(next.definition.curves.C1.through).toHaveLength(3);

    fireEvent.pointerDown(canvas, { clientX: 130, clientY: 130, pointerId: 1, button: 0 });
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(props.onCommit).toHaveBeenCalledOnce();
  });

  it('zooms at the cursor and pans from empty board space', () => {
    const definition = definitionWithPoint();
    const { props, canvas } = harness(definition);
    fireEvent.wheel(canvas, { clientX: 200, clientY: 200, deltaY: -100 });
    expect(props.onCameraChange).toHaveBeenCalledWith(expect.objectContaining({ scale: expect.any(Number) }));
    fireEvent.pointerDown(canvas, { clientX: 400, clientY: 400, pointerId: 1, button: 0 });
    fireEvent.pointerMove(canvas, { clientX: 420, clientY: 410, pointerId: 1 });
    expect(props.onCameraChange).toHaveBeenCalledTimes(2);
    expect(props.onSelectionChange).toHaveBeenCalledWith([]);
  });

  it('renders pieces, seam allowances, markings, notches, darts, and labels', () => {
    const definition = definitionWithPoint();
    definition.segments.D1 = { layer: 'main', from: 'P1', to: 'P1', roles: [] };
    const renderModel = renderFor(definition);
    const edge = { isCurve: false, pointNames: ['P1'], polyline: [{ x: 0, y: 0 }, { x: 100, y: 0 }], cubics: [], start: { x: 0, y: 0 }, end: { x: 100, y: 0 } };
    const cubic = { p0: { x: 0, y: 0 }, c1: { x: 20, y: 10 }, c2: { x: 40, y: 10 }, p3: { x: 60, y: 0 } };
    renderModel.pieces = [{
      id: 'piece', name: 'Fixture piece', cutQuantity: 2, mirrorPair: false,
      boundary: [
        { allowanceMm: 10, edge },
        { allowanceMm: 10, edge: { ...edge, isCurve: true, cubics: [cubic] } },
      ],
      polygon: [{ x: 0, y: 0 }, { x: 100, y: 0 }, { x: 100, y: 100 }],
      centroid: { x: 50, y: 50 },
      seamAllowance: { segments: [{ a: { x: 0, y: 0 }, b: { x: 100, y: 0 } }], curves: [cubic] },
      grainline: { from: 'P1', to: 'P1', a: { x: 20, y: 20 }, b: { x: 80, y: 80 } },
      notches: [
        { point: 'P1', style: 'single', frame: { pos: { x: 30, y: 0 }, tangent: { x: 1, y: 0 }, inward: { x: 0, y: 1 } }, depthMm: 4, widthMm: 6 },
        { point: 'P1', style: 'double', frame: { pos: { x: 50, y: 0 }, tangent: { x: 1, y: 0 }, inward: { x: 0, y: 1 } }, depthMm: 4, widthMm: 6 },
      ],
      dartIntakes: [{ name: 'D1', a: { x: 30, y: 30 }, b: { x: 45, y: 45 } }],
      dartFolds: [{ name: 'D1', a: { x: 35, y: 30 }, b: { x: 50, y: 45 } }],
      drillHoles: [{ center: 'P1', radiusMm: 2, position: { x: 60, y: 60 } }],
      internalPaths: [], foldEdge: null, label: null,
      entityNames: ['P1', 'D1'],
    }];
    harness(definition, { render: renderModel, showSeamAllowance: true });
    expect(screen.getByLabelText('Drafting board')).toBeInTheDocument();
  });


  it('hides pieces when every backing shape layer is hidden', () => {
    const definition = definitionWithPoint();
    definition.layers[0].visible = false;
    definition.segments.S1 = { layer: 'main', from: 'P1', to: 'P1', roles: [] };
    const piece = {
      id: 'piece', name: 'Piece', cutQuantity: 1, mirrorPair: false, boundary: [], polygon: [],
      centroid: { x: 0, y: 0 }, seamAllowance: { segments: [], curves: [] }, grainline: null,
      notches: [], dartIntakes: [], dartFolds: [], drillHoles: [], internalPaths: [], foldEdge: null, label: null, entityNames: ['P1', 'S1'],
    };
    expect(pieceVisible(definition, piece)).toBe(false);
    definition.layers[0].visible = true;
    expect(pieceVisible(definition, piece)).toBe(true);
  });

  it('pans with the middle mouse button without altering the pattern', () => {
    const definition = definitionWithPoint();
    const { props, canvas } = harness(definition);
    fireEvent.pointerDown(canvas, { clientX: 200, clientY: 200, pointerId: 1, button: 1 });
    fireEvent.pointerMove(canvas, { clientX: 220, clientY: 210, pointerId: 1 });
    fireEvent.pointerUp(canvas, { clientX: 220, clientY: 210, pointerId: 1 });
    expect(props.onCameraChange).toHaveBeenCalled();
    expect(props.onCommit).not.toHaveBeenCalled();
    expect(props.onPreview).not.toHaveBeenCalled();
  });
});
