import type { Vec2 } from '../types';

export interface Camera {
  originX: number;
  originY: number;
  scale: number;
}

export const MIN_SCALE = 0.02;
export const MAX_SCALE = 20;

export function worldToScreen(camera: Camera, p: Vec2): Vec2 {
  return { x: (p.x - camera.originX) * camera.scale, y: (p.y - camera.originY) * camera.scale };
}

export function screenToWorld(camera: Camera, p: Vec2): Vec2 {
  return { x: p.x / camera.scale + camera.originX, y: p.y / camera.scale + camera.originY };
}

export function zoomAt(camera: Camera, screenPos: Vec2, factor: number): Camera {
  const scale = clampScale(camera.scale * factor);
  const world = screenToWorld(camera, screenPos);
  return { scale, originX: world.x - screenPos.x / scale, originY: world.y - screenPos.y / scale };
}

export function panBy(camera: Camera, dxPx: number, dyPx: number): Camera {
  return { ...camera, originX: camera.originX - dxPx / camera.scale, originY: camera.originY - dyPx / camera.scale };
}

export function clampScale(scale: number): number {
  return Math.min(MAX_SCALE, Math.max(MIN_SCALE, scale));
}

export function fitCamera(widthMm: number, heightMm: number, viewportPx: { width: number; height: number }, marginPx = 60): Camera {
  const scale = clampScale(
    Math.min((viewportPx.width - marginPx * 2) / Math.max(widthMm, 1), (viewportPx.height - marginPx * 2) / Math.max(heightMm, 1)),
  );
  return {
    scale,
    originX: widthMm / 2 - viewportPx.width / 2 / scale,
    originY: heightMm / 2 - viewportPx.height / 2 / scale,
  };
}

export function cameraForBounds(bounds: { minX: number; minY: number; maxX: number; maxY: number }, viewportPx: { width: number; height: number }, marginPx = 60): Camera {
  const widthMm = Math.max(bounds.maxX - bounds.minX, 1);
  const heightMm = Math.max(bounds.maxY - bounds.minY, 1);
  const scale = clampScale(
    Math.min((viewportPx.width - marginPx * 2) / widthMm, (viewportPx.height - marginPx * 2) / heightMm),
  );
  return {
    scale,
    originX: bounds.minX + widthMm / 2 - viewportPx.width / 2 / scale,
    originY: bounds.minY + heightMm / 2 - viewportPx.height / 2 / scale,
  };
}
