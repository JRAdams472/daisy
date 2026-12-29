import { useCallback, useEffect, useRef, useState } from 'react';
import type { Cubic, RenderedPattern, UnitSystem, Vec2 } from '../types';
import type { WorkbenchSnapshot } from '../app/state';
import { Camera, panBy, screenToWorld, worldToScreen, zoomAt } from '../board/camera';
import { chooseGridSpacing, GridSpacing } from '../board/grid';
import { catmullRomToCubics } from '../board/geometry';
import { hitTest, EntityRef, entityVisible, sameEntity } from '../board/hit';
import { snapPosition } from '../board/snap';
import {
  addCurve,
  addSegment,
  addToDelta,
  ensurePointAt,
  isLiteralPoint,
  moveLiteralPoint,
} from '../board/editing';
import { formatLength } from '../board/units';

export type Tool = 'select' | 'line' | 'curve';

const RULER_PX = 30;
const SNAP_PX = 8;

interface PendingPoint {
  pos: Vec2;
  pointName: string | null;
}

interface DragState {
  kind: 'pan' | 'move-points';
  lastScreen: Vec2;
  startWorld: Vec2;
  pointNames: string[];
  moved: boolean;
  before: WorkbenchSnapshot;
  lastPreview: WorkbenchSnapshot;
}

export interface BoardCanvasProps {
  snapshot: WorkbenchSnapshot;
  render: RenderedPattern;
  camera: Camera;
  units: UnitSystem;
  tool: Tool;
  snapEnabled: boolean;
  showAnnotations: boolean;
  alterationMode: boolean;
  showSeamAllowance: boolean;
  selection: EntityRef[];
  activeLayer: string;
  onCameraChange(camera: Camera): void;
  onPreview(snapshot: WorkbenchSnapshot): void;
  onCommit(snapshot: WorkbenchSnapshot, base?: WorkbenchSnapshot): void;
  onSelectionChange(refs: EntityRef[]): void;
  onDeleteSelection(): void;
  onEditError(message: string): void;
}

function formatTick(mm: number, system: UnitSystem): string {
  if (system === 'metric') {
    const cm = mm / 10;
    return Number.isInteger(cm) ? `${cm}` : cm.toFixed(1);
  }
  const inches = mm / 25.4;
  if (Number.isInteger(inches)) return `${inches}`;
  return formatLength(mm, 'imperial').replace(/"$/, '');
}

function movePoints(
  before: WorkbenchSnapshot,
  pointNames: string[],
  dx: number,
  dy: number,
  alterationMode: boolean,
): WorkbenchSnapshot {
  let definition = before.definition;
  let pointDeltas = before.pointDeltas;
  let changed = false;
  for (const name of new Set(pointNames)) {
    if (!definition.points[name]) continue;
    if (isLiteralPoint(definition, name)) {
      definition = moveLiteralPoint(definition, name, dx, dy);
      changed = true;
    } else if (alterationMode) {
      pointDeltas = addToDelta(pointDeltas, name, dx, dy);
      changed = true;
    }
  }
  return changed ? { definition, pointDeltas } : before;
}


export function pieceVisible(definition: WorkbenchSnapshot['definition'], piece: RenderedPattern['pieces'][number]): boolean {
  const shapeNames = piece.entityNames.filter((name) => definition.segments[name] || definition.curves[name]);
  if (shapeNames.length === 0) return true;
  return shapeNames.some((name) =>
    definition.segments[name]
      ? entityVisible(definition, { kind: 'segment', name })
      : entityVisible(definition, { kind: 'curve', name }),
  );
}

function materializePoints(
  snapshot: WorkbenchSnapshot,
  pending: PendingPoint[],
  layerId: string,
): { snapshot: WorkbenchSnapshot; names: string[] } {
  let definition = snapshot.definition;
  const names: string[] = [];
  for (const point of pending) {
    const result = ensurePointAt(definition, point.pos, point.pointName, layerId);
    definition = result.definition;
    names.push(result.name);
  }
  return { snapshot: { ...snapshot, definition }, names };
}

export function BoardCanvas(props: BoardCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const containerRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 800, height: 600 });
  const [cursor, setCursor] = useState<Vec2>({ x: RULER_PX, y: RULER_PX });
  const [pendingLine, setPendingLine] = useState<PendingPoint | null>(null);
  const [pendingCurve, setPendingCurve] = useState<PendingPoint[]>([]);
  const dragRef = useRef<DragState | null>(null);
  const spaceRef = useRef(false);

  const {
    snapshot,
    render,
    camera,
    units,
    tool,
    snapEnabled,
    showAnnotations,
    alterationMode,
    showSeamAllowance,
    selection,
  } = props;
  const definition = snapshot.definition;
  const spacing: GridSpacing = chooseGridSpacing(1 / camera.scale, units);
  const tolMm = SNAP_PX / camera.scale;
  const cursorWorld = screenToWorld(camera, { x: cursor.x - RULER_PX, y: cursor.y - RULER_PX });
  const snapped = snapPosition(definition, render, cursorWorld, tolMm, spacing, snapEnabled);

  useEffect(() => {
    setPendingLine(null);
    setPendingCurve([]);
  }, [tool, definition]);

  useEffect(() => {
    const element = containerRef.current;
    if (!element) return;
    const observer = new ResizeObserver(() => setSize({ width: element.clientWidth, height: element.clientHeight }));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const down = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (event.code === 'Space' && target?.tagName !== 'INPUT' && target?.tagName !== 'TEXTAREA') {
        spaceRef.current = true;
        event.preventDefault();
      }
    };
    const up = (event: KeyboardEvent) => {
      if (event.code === 'Space') spaceRef.current = false;
    };
    window.addEventListener('keydown', down);
    window.addEventListener('keyup', up);
    return () => {
      window.removeEventListener('keydown', down);
      window.removeEventListener('keyup', up);
    };
  }, []);

  const toDrawingArea = useCallback((point: Vec2): Vec2 => ({ x: point.x + RULER_PX, y: point.y + RULER_PX }), []);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.max(1, Math.floor(size.width * dpr));
    canvas.height = Math.max(1, Math.floor(size.height * dpr));
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.scale(dpr, dpr);
    ctx.font = '10px Aptos, system-ui, sans-serif';
    ctx.fillStyle = '#f7f3ea';
    ctx.fillRect(0, 0, size.width, size.height);

    const w2s = (point: Vec2): Vec2 => toDrawingArea(worldToScreen(camera, point));
    const topLeftWorld = screenToWorld(camera, { x: 0, y: 0 });
    const bottomRightWorld = screenToWorld(camera, { x: size.width - RULER_PX, y: size.height - RULER_PX });

    ctx.save();
    ctx.beginPath();
    ctx.rect(RULER_PX, RULER_PX, size.width - RULER_PX, size.height - RULER_PX);
    ctx.clip();

    const drawGridLines = (stepMm: number, color: string) => {
      ctx.strokeStyle = color;
      ctx.lineWidth = 1;
      ctx.beginPath();
      const x0 = Math.floor(topLeftWorld.x / stepMm) * stepMm;
      for (let x = x0; x <= bottomRightWorld.x; x += stepMm) {
        const sx = w2s({ x, y: 0 }).x;
        ctx.moveTo(sx, RULER_PX);
        ctx.lineTo(sx, size.height);
      }
      const y0 = Math.floor(topLeftWorld.y / stepMm) * stepMm;
      for (let y = y0; y <= bottomRightWorld.y; y += stepMm) {
        const sy = w2s({ x: 0, y }).y;
        ctx.moveTo(RULER_PX, sy);
        ctx.lineTo(size.width, sy);
      }
      ctx.stroke();
    };
    drawGridLines(spacing.minorMm, 'rgba(78, 67, 48, 0.08)');
    drawGridLines(spacing.majorMm, 'rgba(78, 67, 48, 0.16)');

    const strokeCubics = (cubics: Cubic[]) => {
      if (cubics.length === 0) return;
      const first = w2s(cubics[0].p0);
      ctx.moveTo(first.x, first.y);
      for (const cubic of cubics) {
        const c1 = w2s(cubic.c1);
        const c2 = w2s(cubic.c2);
        const p3 = w2s(cubic.p3);
        ctx.bezierCurveTo(c1.x, c1.y, c2.x, c2.y, p3.x, p3.y);
      }
    };

    // Schema lines and curves.
    for (const [name, edge] of Object.entries(render.segments)) {
      const segment = definition.segments[name];
      if (!segment || !entityVisible(definition, { kind: 'segment', name })) continue;
      const selected = selection.some((ref) => ref.kind === 'segment' && ref.name === name);
      const a = w2s(edge.start);
      const b = w2s(edge.end);
      ctx.strokeStyle = selected ? '#b66a17' : segment.layer === 'construction' ? '#7b8794' : '#263238';
      ctx.lineWidth = selected ? 2.4 : 1.35;
      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      ctx.stroke();
    }
    for (const [name, edge] of Object.entries(render.curves)) {
      const curve = definition.curves[name];
      if (!curve || !entityVisible(definition, { kind: 'curve', name })) continue;
      const selected = selection.some((ref) => ref.kind === 'curve' && ref.name === name);
      ctx.strokeStyle = selected ? '#b66a17' : '#245c94';
      ctx.lineWidth = selected ? 2.4 : 1.5;
      ctx.beginPath();
      strokeCubics(edge.cubics);
      ctx.stroke();
    }

    // Pattern pieces and production markings from the Rust render model.
    for (const piece of render.pieces) {
      if (!pieceVisible(definition, piece)) continue;
      ctx.lineWidth = 2;
      ctx.strokeStyle = '#17202a';
      ctx.beginPath();
      for (const boundary of piece.boundary) {
        if (boundary.edge.isCurve) strokeCubics(boundary.edge.cubics);
        else {
          const start = w2s(boundary.edge.start);
          const end = w2s(boundary.edge.end);
          ctx.moveTo(start.x, start.y);
          ctx.lineTo(end.x, end.y);
        }
      }
      ctx.stroke();

      if (showSeamAllowance) {
        ctx.strokeStyle = '#2f6690';
        ctx.lineWidth = 1;
        ctx.setLineDash([5, 4]);
        ctx.beginPath();
        for (const segment of piece.seamAllowance.segments) {
          const a = w2s(segment.a);
          const b = w2s(segment.b);
          ctx.moveTo(a.x, a.y);
          ctx.lineTo(b.x, b.y);
        }
        strokeCubics(piece.seamAllowance.curves);
        ctx.stroke();
        ctx.setLineDash([]);
      }

      ctx.lineWidth = 1;
      for (const dart of piece.dartIntakes) {
        if (!entityVisible(definition, { kind: 'segment', name: dart.name })) continue;
        const a = w2s(dart.a);
        const b = w2s(dart.b);
        ctx.strokeStyle = '#5f6b73';
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.moveTo(a.x, a.y);
        ctx.lineTo(b.x, b.y);
        ctx.stroke();
        ctx.setLineDash([]);
      }
      for (const dart of piece.dartFolds) {
        if (!entityVisible(definition, { kind: 'segment', name: dart.name })) continue;
        const a = w2s(dart.a);
        const b = w2s(dart.b);
        ctx.strokeStyle = '#7b8794';
        ctx.setLineDash([1.5, 3]);
        ctx.beginPath();
        ctx.moveTo(a.x, a.y);
        ctx.lineTo(b.x, b.y);
        ctx.stroke();
        ctx.setLineDash([]);
      }

      if (piece.grainline) {
        const a = w2s(piece.grainline.a);
        const b = w2s(piece.grainline.b);
        ctx.strokeStyle = '#315f46';
        ctx.lineWidth = 1.4;
        ctx.beginPath();
        ctx.moveTo(a.x, a.y);
        ctx.lineTo(b.x, b.y);
        const angle = Math.atan2(b.y - a.y, b.x - a.x);
        for (const [tip, direction] of [
          [b, angle],
          [a, angle + Math.PI],
        ] as const) {
          for (const offset of [(Math.PI * 5) / 6, (-Math.PI * 5) / 6]) {
            ctx.moveTo(tip.x, tip.y);
            ctx.lineTo(tip.x + Math.cos(direction + offset) * 8, tip.y + Math.sin(direction + offset) * 8);
          }
        }
        ctx.stroke();
      }

      for (const notch of piece.notches) {
        if (!notch.frame) continue;
        const drawNotch = (worldTip: Vec2) => {
          const tip = w2s(worldTip);
          const tangent = notch.frame!.tangent;
          const inward = notch.frame!.inward;
          const halfWidth = (notch.widthMm / 2) * camera.scale;
          const depth = notch.depthMm * camera.scale;
          const apex = { x: tip.x + inward.x * depth, y: tip.y + inward.y * depth };
          ctx.strokeStyle = '#17202a';
          ctx.lineWidth = 1.3;
          ctx.beginPath();
          ctx.moveTo(tip.x - tangent.x * halfWidth, tip.y - tangent.y * halfWidth);
          ctx.lineTo(apex.x, apex.y);
          ctx.lineTo(tip.x + tangent.x * halfWidth, tip.y + tangent.y * halfWidth);
          ctx.stroke();
        };
        if (notch.style === 'single') drawNotch(notch.frame.pos);
        else {
          drawNotch({ x: notch.frame.pos.x + notch.frame.tangent.x * 4, y: notch.frame.pos.y + notch.frame.tangent.y * 4 });
          drawNotch({ x: notch.frame.pos.x - notch.frame.tangent.x * 4, y: notch.frame.pos.y - notch.frame.tangent.y * 4 });
        }
      }

      for (const hole of piece.drillHoles) {
        const center = w2s(hole.position);
        ctx.strokeStyle = '#5f6b73';
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.arc(center.x, center.y, Math.max(2, hole.radiusMm * camera.scale), 0, Math.PI * 2);
        ctx.stroke();
      }

      const centroid = w2s(piece.centroid);
      ctx.fillStyle = 'rgba(23, 32, 42, 0.72)';
      ctx.font = '600 11px Aptos, system-ui, sans-serif';
      ctx.textAlign = 'center';
      ctx.fillText(piece.name, centroid.x, centroid.y);
      ctx.font = '9px Aptos, system-ui, sans-serif';
      ctx.fillText(`Cut ${piece.cutQuantity}`, centroid.x, centroid.y + 12);
      ctx.textAlign = 'left';
      ctx.font = '10px Aptos, system-ui, sans-serif';
    }

    // Point handles and labels. Greedy label collision avoidance keeps dense
    // construction areas legible; selected points always retain their label.
    const placedLabels: Array<{ x: number; y: number; width: number; height: number }> = [];
    for (const [name, point] of Object.entries(render.points)) {
      if (!entityVisible(definition, { kind: 'point', name })) continue;
      const screen = w2s(point);
      const selected = selection.some((ref) => ref.kind === 'point' && ref.name === name);
      const altered = !!snapshot.pointDeltas[name];
      ctx.fillStyle = selected ? '#b66a17' : isLiteralPoint(definition, name) ? '#f7f3ea' : '#245c94';
      ctx.strokeStyle = altered ? '#7c3aed' : selected ? '#7a4310' : '#263238';
      ctx.lineWidth = altered ? 2.4 : 1.3;
      ctx.beginPath();
      ctx.arc(screen.x, screen.y, selected ? 4.5 : 3.4, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
      if (showAnnotations || selected) {
        ctx.fillStyle = altered ? '#7c3aed' : '#4b5563';
        const labelX = screen.x + 6;
        const labelY = screen.y - 6;
        const width = ctx.measureText(name).width;
        const collision = placedLabels.some((box) =>
          labelX < box.x + box.width &&
          labelX + width > box.x &&
          labelY - 9 < box.y + box.height &&
          labelY + 3 > box.y,
        );
        if (!collision || selected) {
          ctx.fillText(name, labelX, labelY);
          placedLabels.push({ x: labelX, y: labelY - 9, width, height: 12 });
        }
      }
    }

    if (pendingLine) {
      const a = w2s(pendingLine.pos);
      const b = w2s(tool === 'line' ? snapped.pos : cursorWorld);
      ctx.strokeStyle = '#245c94';
      ctx.lineWidth = 1;
      ctx.setLineDash([5, 4]);
      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      ctx.stroke();
      ctx.setLineDash([]);
      if (tool === 'line') {
        const lengthMm = Math.hypot(snapped.pos.x - pendingLine.pos.x, snapped.pos.y - pendingLine.pos.y);
        ctx.fillStyle = '#245c94';
        ctx.fillText(formatLength(lengthMm, units), (a.x + b.x) / 2 + 8, (a.y + b.y) / 2 - 6);
      }
    }

    if (pendingCurve.length > 0) {
      const points = [...pendingCurve.map((point) => point.pos), tool === 'curve' ? snapped.pos : cursorWorld];
      if (points.length >= 2) {
        ctx.strokeStyle = '#245c94';
        ctx.lineWidth = 1;
        ctx.setLineDash([5, 4]);
        ctx.beginPath();
        strokeCubics(catmullRomToCubics(points));
        ctx.stroke();
        ctx.setLineDash([]);
      }
    }

    if ((tool === 'line' || tool === 'curve') && (snapped.pointName || snapped.snappedToGrid)) {
      const screen = w2s(snapped.pos);
      ctx.strokeStyle = snapped.pointName ? '#315f46' : '#7b8794';
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.arc(screen.x, screen.y, 6, 0, Math.PI * 2);
      ctx.stroke();
    }
    ctx.restore();

    // Rulers.
    ctx.fillStyle = '#eee8da';
    ctx.fillRect(0, 0, size.width, RULER_PX);
    ctx.fillRect(0, 0, RULER_PX, size.height);
    ctx.strokeStyle = '#b9ad98';
    ctx.beginPath();
    ctx.moveTo(0, RULER_PX + 0.5);
    ctx.lineTo(size.width, RULER_PX + 0.5);
    ctx.moveTo(RULER_PX + 0.5, 0);
    ctx.lineTo(RULER_PX + 0.5, size.height);
    ctx.stroke();
    ctx.fillStyle = '#514636';
    ctx.strokeStyle = '#8f816c';
    const drawRulerTicks = (horizontal: boolean) => {
      ctx.beginPath();
      const start = horizontal ? topLeftWorld.x : topLeftWorld.y;
      const end = horizontal ? bottomRightWorld.x : bottomRightWorld.y;
      const first = Math.floor(start / spacing.minorMm) * spacing.minorMm;
      for (let value = first; value <= end; value += spacing.minorMm) {
        const major = Math.abs(value / spacing.majorMm - Math.round(value / spacing.majorMm)) < 1e-9;
        const screen = horizontal ? w2s({ x: value, y: 0 }).x : w2s({ x: 0, y: value }).y;
        const tickLength = major ? 9 : 4;
        if (horizontal) {
          ctx.moveTo(screen, RULER_PX);
          ctx.lineTo(screen, RULER_PX - tickLength);
          if (major) ctx.fillText(formatTick(value, units), screen + 3, RULER_PX - 11);
        } else {
          ctx.moveTo(RULER_PX, screen);
          ctx.lineTo(RULER_PX - tickLength, screen);
          if (major) {
            ctx.save();
            ctx.translate(RULER_PX - 11, screen - 3);
            ctx.rotate(-Math.PI / 2);
            ctx.fillText(formatTick(value, units), 0, 0);
            ctx.restore();
          }
        }
      }
      ctx.stroke();
    };
    drawRulerTicks(true);
    drawRulerTicks(false);
    ctx.fillStyle = '#eee8da';
    ctx.fillRect(0, 0, RULER_PX, RULER_PX);
    ctx.fillStyle = '#6b5d48';
    ctx.fillText(units === 'metric' ? 'cm' : 'in', 7, 18);
  });

  const eventPos = (event: { clientX: number; clientY: number }): Vec2 => {
    const rect = canvasRef.current?.getBoundingClientRect();
    return { x: event.clientX - (rect?.left ?? 0), y: event.clientY - (rect?.top ?? 0) };
  };
  const worldAt = (screen: Vec2): Vec2 => screenToWorld(camera, { x: screen.x - RULER_PX, y: screen.y - RULER_PX });
  const snapAt = (world: Vec2) => snapPosition(definition, render, world, tolMm, spacing, snapEnabled);

  const finishCurve = useCallback(
    (pending = pendingCurve) => {
      if (pending.length < 2) {
        setPendingCurve([]);
        return;
      }
      try {
        const materialized = materializePoints(snapshot, pending, props.activeLayer);
        const created = addCurve(materialized.snapshot.definition, materialized.names, 1, props.activeLayer);
        props.onCommit({ ...materialized.snapshot, definition: created.definition });
      } catch (error) {
        props.onEditError(error instanceof Error ? error.message : String(error));
      }
      setPendingCurve([]);
    },
    [pendingCurve, props, snapshot],
  );

  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA' || target?.tagName === 'SELECT') return;
      if (event.key === 'Escape') {
        setPendingLine(null);
        setPendingCurve([]);
      } else if (event.key === 'Enter' && tool === 'curve') {
        finishCurve();
      } else if ((event.key === 'Delete' || event.key === 'Backspace') && selection.length > 0) {
        props.onDeleteSelection();
      }
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, [finishCurve, props, selection.length, tool]);

  const pointsForHit = (hit: EntityRef): string[] => {
    if (hit.kind === 'point') return [hit.name];
    if (hit.kind === 'segment') {
      const segment = definition.segments[hit.name];
      return segment ? [segment.from, segment.to] : [];
    }
    return definition.curves[hit.name]?.through ?? [];
  };

  const onPointerDown = (event: React.PointerEvent) => {
    if (event.button === 1) event.preventDefault();
    const pos = eventPos(event);
    setCursor(pos);
    (event.target as Element).setPointerCapture(event.pointerId);
    const world = worldAt(pos);
    if (event.button === 1 || spaceRef.current) {
      dragRef.current = { kind: 'pan', lastScreen: pos, startWorld: world, pointNames: [], moved: false, before: snapshot, lastPreview: snapshot };
      return;
    }
    if (event.button !== 0 || pos.x < RULER_PX || pos.y < RULER_PX) return;

    if (tool === 'select') {
      const hit = hitTest(definition, render, world, tolMm);
      if (!hit) {
        if (!event.shiftKey) props.onSelectionChange([]);
        dragRef.current = { kind: 'pan', lastScreen: pos, startWorld: world, pointNames: [], moved: false, before: snapshot, lastPreview: snapshot };
        return;
      }
      const ref: EntityRef = { kind: hit.kind, name: hit.name };
      const alreadySelected = selection.some((candidate) => sameEntity(candidate, ref));
      const nextSelection = event.shiftKey
        ? alreadySelected
          ? selection.filter((candidate) => !sameEntity(candidate, ref))
          : [...selection, ref]
        : [ref];
      props.onSelectionChange(nextSelection);
      const pointNames = hit.kind === 'point' && alreadySelected
        ? nextSelection.filter((candidate) => candidate.kind === 'point').map((candidate) => candidate.name)
        : pointsForHit(ref);
      dragRef.current = { kind: 'move-points', lastScreen: pos, startWorld: world, pointNames, moved: false, before: snapshot, lastPreview: snapshot };
    } else if (tool === 'line') {
      const snap = snapAt(world);
      if (!pendingLine) {
        setPendingLine({ pos: snap.pos, pointName: snap.pointName });
      } else {
        try {
          const materialized = materializePoints(snapshot, [pendingLine, { pos: snap.pos, pointName: snap.pointName }], props.activeLayer);
          if (materialized.names[0] === materialized.names[1]) throw new Error('A line needs two distinct points');
          const created = addSegment(materialized.snapshot.definition, materialized.names[0], materialized.names[1], props.activeLayer);
          props.onCommit({ ...materialized.snapshot, definition: created.definition });
        } catch (error) {
          props.onEditError(error instanceof Error ? error.message : String(error));
        }
        setPendingLine(null);
      }
    } else if (tool === 'curve') {
      const snap = snapAt(world);
      setPendingCurve((previous) => [...previous, { pos: snap.pos, pointName: snap.pointName }]);
    }
  };

  const onPointerMove = (event: React.PointerEvent) => {
    const pos = eventPos(event);
    setCursor(pos);
    const drag = dragRef.current;
    if (!drag) return;
    if (drag.kind === 'pan') {
      props.onCameraChange(panBy(camera, pos.x - drag.lastScreen.x, pos.y - drag.lastScreen.y));
      drag.lastScreen = pos;
      drag.moved = true;
      return;
    }
    const world = worldAt(pos);
    const dx = world.x - drag.startWorld.x;
    const dy = world.y - drag.startWorld.y;
    if (dx !== 0 || dy !== 0) drag.moved = true;
    const preview = movePoints(drag.before, drag.pointNames, dx, dy, alterationMode);
    drag.lastPreview = preview;
    props.onPreview(preview);
  };

  const onPointerUp = () => {
    const drag = dragRef.current;
    dragRef.current = null;
    if (drag?.kind === 'move-points' && drag.moved && drag.lastPreview !== drag.before) {
      props.onCommit(drag.lastPreview, drag.before);
    }
  };

  const onDoubleClick = () => {
    if (tool !== 'curve') return;
    const trimmed = pendingCurve.slice(0, -1);
    finishCurve(trimmed);
  };

  const onWheel = (event: React.WheelEvent) => {
    const pos = eventPos(event);
    const drawingPos = { x: pos.x - RULER_PX, y: pos.y - RULER_PX };
    props.onCameraChange(zoomAt(camera, drawingPos, Math.exp(-event.deltaY * 0.0015)));
  };

  const cursorStyle = dragRef.current?.kind === 'pan' || spaceRef.current ? 'grabbing' : tool === 'select' ? 'default' : 'crosshair';

  return (
    <div ref={containerRef} className="board-canvas-shell" data-testid="board-canvas-shell">
      <canvas
        ref={canvasRef}
        aria-label="Drafting board"
        style={{ width: size.width, height: size.height, cursor: cursorStyle }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onDoubleClick={onDoubleClick}
        onWheel={onWheel}
      />
      <div className="board-status" aria-live="polite">
        {formatLength(cursorWorld.x, units)} x {formatLength(cursorWorld.y, units)}
        {alterationMode ? ' | alteration mode' : ''}
      </div>
    </div>
  );
}
