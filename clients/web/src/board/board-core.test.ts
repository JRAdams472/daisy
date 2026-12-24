import { describe, expect, it } from 'vitest';
import { cameraForBounds, fitCamera, panBy, screenToWorld, worldToScreen, zoomAt } from './camera';
import { chooseGridSpacing } from './grid';
import { formatLength, parseLength } from './units';
import { catmullRomToCubics, distToCubics, distToSegment, evalCubic } from './geometry';

describe('camera', () => {
  it('round-trips world and screen coordinates', () => {
    const camera = { originX: 10, originY: -20, scale: 2 };
    const world = { x: 30, y: 40 };
    expect(screenToWorld(camera, worldToScreen(camera, world))).toEqual(world);
  });

  it('pans and zooms about the requested screen position', () => {
    const camera = { originX: 0, originY: 0, scale: 1 };
    expect(panBy(camera, 10, 20)).toMatchObject({ originX: -10, originY: -20 });
    const zoomed = zoomAt(camera, { x: 100, y: 50 }, 2);
    expect(zoomed.scale).toBe(2);
    expect(screenToWorld(zoomed, { x: 100, y: 50 })).toEqual({ x: 100, y: 50 });
  });

  it('frames explicit bounds', () => {
    const camera = cameraForBounds({ minX: 10, minY: 20, maxX: 110, maxY: 120 }, { width: 220, height: 220 }, 10);
    expect(camera.scale).toBeGreaterThan(0);
    expect(Number.isFinite(camera.originX)).toBe(true);
    expect(fitCamera(100, 100, { width: 300, height: 300 }).scale).toBeGreaterThan(0);
  });
});

describe('grid and units', () => {
  it('chooses useful metric and imperial spacing', () => {
    expect(chooseGridSpacing(1, 'metric').minorMm).toBe(10);
    expect(chooseGridSpacing(10, 'metric').minorMm).toBe(100);
    expect(chooseGridSpacing(25.4 / 96, 'imperial').minorMm).toBeCloseTo(25.4 / 8);
  });

  it('parses and formats canonical millimetres', () => {
    expect(parseLength('96 cm', 'metric')).toBe(960);
    expect(parseLength('2 in', 'imperial')).toBeCloseTo(50.8);
    expect(parseLength('3/4', 'imperial')).toBeCloseTo(19.05);
    expect(formatLength(960, 'metric')).toBe('96.0 cm');
    expect(formatLength(25.4, 'imperial')).toBe('1"');
    expect(formatLength(19.05, 'imperial')).toBe('3/4"');
    expect(() => parseLength('not a length', 'metric')).toThrow();
  });
});

describe('geometry', () => {
  const cubic = { p0: { x: 0, y: 0 }, c1: { x: 10, y: 0 }, c2: { x: 20, y: 10 }, p3: { x: 30, y: 10 } };
  it('evaluates, flattens, and bounds cubics', () => {
    expect(evalCubic(cubic, 0)).toEqual(cubic.p0);
    expect(evalCubic(cubic, 1)).toEqual(cubic.p3);
    expect(distToCubics({ x: 15, y: 0 }, [cubic], 8)).toBeLessThan(5);
    expect(distToSegment({ x: 5, y: 5 }, { x: 0, y: 0 }, { x: 10, y: 0 })).toBe(5);
  });

  it('converts Catmull-Rom point chains to cubic segments', () => {
    const cubics = catmullRomToCubics([{ x: 0, y: 0 }, { x: 10, y: 5 }, { x: 20, y: 0 }]);
    expect(cubics).toHaveLength(2);
    expect(cubics[0].p0).toEqual({ x: 0, y: 0 });
    expect(cubics[1].p3).toEqual({ x: 20, y: 0 });
  });
});
