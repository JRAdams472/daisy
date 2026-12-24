import type { Cubic, Vec2 } from '../types';

export function add(a: Vec2, b: Vec2): Vec2 {
  return { x: a.x + b.x, y: a.y + b.y };
}
export function sub(a: Vec2, b: Vec2): Vec2 {
  return { x: a.x - b.x, y: a.y - b.y };
}
export function scale(a: Vec2, k: number): Vec2 {
  return { x: a.x * k, y: a.y * k };
}
export function dot(a: Vec2, b: Vec2): number {
  return a.x * b.x + a.y * b.y;
}
export function len(a: Vec2): number {
  return Math.hypot(a.x, a.y);
}
export function dist(a: Vec2, b: Vec2): number {
  return len(sub(a, b));
}

export function evalCubic(c: Cubic, t: number): Vec2 {
  const mt = 1 - t;
  const mt2 = mt * mt;
  const t2 = t * t;
  return {
    x: mt2 * mt * c.p0.x + 3 * mt2 * t * c.c1.x + 3 * mt * t2 * c.c2.x + t2 * t * c.p3.x,
    y: mt2 * mt * c.p0.y + 3 * mt2 * t * c.c1.y + 3 * mt * t2 * c.c2.y + t2 * t * c.p3.y,
  };
}

export function distToSegment(p: Vec2, a: Vec2, b: Vec2): number {
  const ab = sub(b, a);
  const lenSq = dot(ab, ab);
  if (lenSq === 0) return dist(p, a);
  const t = Math.max(0, Math.min(1, dot(sub(p, a), ab) / lenSq));
  return dist(p, { x: a.x + ab.x * t, y: a.y + ab.y * t });
}

export function distToCubics(p: Vec2, cubics: Cubic[], stepsPerSeg = 16): number {
  let min = Infinity;
  for (const cubic of cubics) {
    for (let i = 0; i <= stepsPerSeg; i++) {
      min = Math.min(min, dist(p, evalCubic(cubic, i / stepsPerSeg)));
    }
  }
  return min;
}

export function catmullRomToCubics(points: Vec2[], tension = 1): Cubic[] {
  if (points.length < 2) return [];
  const cubics: Cubic[] = [];
  for (let i = 0; i < points.length - 1; i++) {
    const p0 = points[Math.max(0, i - 1)];
    const p1 = points[i];
    const p2 = points[i + 1];
    const p3 = points[Math.min(points.length - 1, i + 2)];
    cubics.push({
      p0: p1,
      c1: { x: p1.x + ((p2.x - p0.x) * tension) / 6, y: p1.y + ((p2.y - p0.y) * tension) / 6 },
      c2: { x: p2.x - ((p3.x - p1.x) * tension) / 6, y: p2.y - ((p3.y - p1.y) * tension) / 6 },
      p3: p2,
    });
  }
  return cubics;
}
