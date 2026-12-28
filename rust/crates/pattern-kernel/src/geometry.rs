use crate::error::{KernelError, KernelResult};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const EPSILON: f64 = 1e-9;
pub const MM_PER_INCH: f64 = 25.4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

pub fn add(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x + b.x, a.y + b.y)
}

pub fn sub(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x - b.x, a.y - b.y)
}

pub fn scale(v: Vec2, s: f64) -> Vec2 {
    Vec2::new(v.x * s, v.y * s)
}

pub fn dot(a: Vec2, b: Vec2) -> f64 {
    a.x * b.x + a.y * b.y
}

pub fn len(v: Vec2) -> f64 {
    v.x.hypot(v.y)
}

pub fn dist(a: Vec2, b: Vec2) -> f64 {
    len(sub(b, a))
}

pub fn normalize(v: Vec2) -> KernelResult<Vec2> {
    let l = len(v);
    if l < EPSILON {
        return Err(KernelError::evaluation(
            "Cannot normalize zero-length vector",
        ));
    }
    Ok(scale(v, 1.0 / l))
}

pub fn perp(v: Vec2) -> Vec2 {
    Vec2::new(-v.y, v.x)
}

pub fn lerp(a: Vec2, b: Vec2, t: f64) -> Vec2 {
    add(a, scale(sub(b, a), t))
}

pub fn from_angle(deg: f64) -> Vec2 {
    let rad = deg.to_radians();
    Vec2::new(rad.cos(), rad.sin())
}

pub fn nearly_equal(a: Vec2, b: Vec2, epsilon: f64) -> bool {
    dist(a, b) < epsilon
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Cubic {
    pub p0: Vec2,
    pub c1: Vec2,
    pub c2: Vec2,
    pub p3: Vec2,
}

pub fn eval_cubic(curve: Cubic, t: f64) -> Vec2 {
    let mt = 1.0 - t;
    let a = scale(curve.p0, mt * mt * mt);
    let b = scale(curve.c1, 3.0 * mt * mt * t);
    let c = scale(curve.c2, 3.0 * mt * t * t);
    let d = scale(curve.p3, t * t * t);
    add(add(a, b), add(c, d))
}

pub fn cubic_derivative(curve: Cubic, t: f64) -> Vec2 {
    let mt = 1.0 - t;
    let a = scale(sub(curve.c1, curve.p0), 3.0 * mt * mt);
    let b = scale(sub(curve.c2, curve.c1), 6.0 * mt * t);
    let c = scale(sub(curve.p3, curve.c2), 3.0 * t * t);
    add(add(a, b), c)
}

pub fn offset_cubic(
    curve: Cubic,
    distance_mm: f64,
    side: i8,
    steps: usize,
) -> KernelResult<Vec<Cubic>> {
    if steps == 0 {
        return Err(KernelError::validation(
            "offset_cubic requires at least one step",
        ));
    }
    let side = if side >= 0 { 1.0 } else { -1.0 };
    let mut pts = Vec::new();
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let p = eval_cubic(curve, t);
        let d = cubic_derivative(curve, t);
        let n = if len(d) < EPSILON {
            Vec2::new(0.0, 0.0)
        } else {
            scale(perp(normalize(d)?), distance_mm * side)
        };
        let q = add(p, n);
        if pts.last().is_none_or(|last| dist(*last, q) > EPSILON) {
            pts.push(q);
        }
    }
    catmull_rom_to_cubics(&pts, 0.9)
}

pub fn split_cubic(curve: Cubic, t: f64) -> [Cubic; 2] {
    let q0 = lerp(curve.p0, curve.c1, t);
    let q1 = lerp(curve.c1, curve.c2, t);
    let q2 = lerp(curve.c2, curve.p3, t);
    let r0 = lerp(q0, q1, t);
    let r1 = lerp(q1, q2, t);
    let mid = lerp(r0, r1, t);
    [
        Cubic {
            p0: curve.p0,
            c1: q0,
            c2: r0,
            p3: mid,
        },
        Cubic {
            p0: mid,
            c1: r1,
            c2: q2,
            p3: curve.p3,
        },
    ]
}

pub fn cubic_length(curve: Cubic, steps: usize) -> KernelResult<f64> {
    if steps == 0 {
        return Err(KernelError::validation(
            "cubic_length requires at least one step",
        ));
    }
    let mut total = 0.0;
    let mut prev = curve.p0;
    for i in 1..=steps {
        let p = eval_cubic(curve, i as f64 / steps as f64);
        total += dist(prev, p);
        prev = p;
    }
    Ok(total)
}

pub fn catmull_rom_to_cubics(points: &[Vec2], tension: f64) -> KernelResult<Vec<Cubic>> {
    if points.len() < 2 {
        return Err(KernelError::validation(
            "Need at least 2 points for a curve",
        ));
    }
    if !(tension > 0.0 && tension <= 1.0) {
        return Err(KernelError::validation("Curve tension must be in (0, 1]"));
    }
    if points.len() == 2 {
        let p0 = points[0];
        let p1 = points[1];
        return Ok(vec![Cubic {
            p0,
            c1: lerp(p0, p1, 1.0 / 3.0),
            c2: lerp(p0, p1, 2.0 / 3.0),
            p3: p1,
        }]);
    }

    let mut padded = Vec::with_capacity(points.len() + 2);
    padded.push(points[0]);
    padded.extend_from_slice(points);
    padded.push(points[points.len() - 1]);

    let mut segments = Vec::with_capacity(points.len() - 1);
    for i in 0..points.len() - 1 {
        let p0 = padded[i];
        let p1 = padded[i + 1];
        let p2 = padded[i + 2];
        let p3 = padded[i + 3];
        segments.push(Cubic {
            p0: p1,
            c1: add(p1, scale(sub(p2, p0), tension / 6.0)),
            c2: sub(p2, scale(sub(p3, p1), tension / 6.0)),
            p3: p2,
        });
    }
    Ok(segments)
}

/// Even-odd ray-casting containment test for a polygon boundary.
///
/// Robust for simple polygons including deep concavities; used to probe
/// which side of a boundary edge is exterior fabric.
pub fn point_in_polygon(p: Vec2, polygon: &[Vec2]) -> bool {
    let mut inside = false;
    let n = polygon.len();
    if n < 3 {
        return false;
    }
    for i in 0..n {
        let a = polygon[i];
        let b = polygon[(i + 1) % n];
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }
    inside
}

pub fn signed_area(polygon: &[Vec2]) -> f64 {
    if polygon.len() < 2 {
        return 0.0;
    }
    let mut area = 0.0;
    for i in 0..polygon.len() {
        let a = polygon[i];
        let b = polygon[(i + 1) % polygon.len()];
        area += a.x * b.y - b.x * a.y;
    }
    area / 2.0
}

pub fn polygon_centroid(polygon: &[Vec2]) -> KernelResult<Vec2> {
    if polygon.is_empty() {
        return Err(KernelError::validation(
            "Cannot compute the centroid of an empty polygon",
        ));
    }
    let mut area_twice = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;
    for i in 0..polygon.len() {
        let a = polygon[i];
        let b = polygon[(i + 1) % polygon.len()];
        let cross = a.x * b.y - b.x * a.y;
        area_twice += cross;
        cx += (a.x + b.x) * cross;
        cy += (a.y + b.y) * cross;
    }
    if area_twice.abs() < EPSILON {
        let sum = polygon.iter().fold(Vec2::default(), |acc, p| add(acc, *p));
        return Ok(scale(sum, 1.0 / polygon.len() as f64));
    }
    Ok(Vec2::new(cx / (3.0 * area_twice), cy / (3.0 * area_twice)))
}

pub fn round_half_up(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

pub fn round_to_step(value: f64, step: f64) -> KernelResult<f64> {
    if !matches!(step.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater)) {
        return Err(KernelError::evaluation("Round step must be positive"));
    }
    Ok(round_half_up(value / step) * step)
}

pub fn drafting_increment_mm(is_imperial: bool) -> f64 {
    if is_imperial {
        MM_PER_INCH / 4.0
    } else {
        5.0
    }
}
