//! Self-intersection scan and positional repair for self-collision
//! activation (#33).
//!
//! The upstream solver correctly refuses to advance a self-intersecting
//! cloth once self-collision is enabled, so activation requires a verifiably
//! intersection-free state. Measured evidence on the canonical skirt: the
//! crude wrap starts with ~135 genuine crossing pairs, stitching tension
//! untangles all but ~10 shallow residual crossings within twenty substeps,
//! and a single millimetre-scale push-apart pass then eliminates the
//! remainder. Repair at activation time is therefore bounded and local,
//! while repair of the raw wrap diverges — the stage schedule does the heavy
//! untangling, this module finishes it.
//!
//! Everything here is deterministic: pair enumeration order is fixed, and
//! displacement accumulation follows that order with no floating-point
//! reduction reordering.

use rapier_cloth_core::collision::geometry::triangles_intersect;
use rapier_cloth_core::collision::geometry::{closest_segments, closest_triangle};
use rapier_cloth_core::Vec3;

/// Outcome of a repair attempt, recorded in drape diagnostics.
#[derive(Clone, Debug, PartialEq)]
pub struct RepairOutcome {
    /// Crossing pairs present when repair started.
    pub initial_pairs: usize,
    /// Crossing pairs remaining after the final iteration.
    pub final_pairs: usize,
    /// Push-apart iterations applied.
    pub iterations: usize,
    /// Whether the cloth is verifiably intersection-free afterwards.
    pub converged: bool,
}

fn triangle_normal(positions: &[Vec3], tri: [u32; 3]) -> Vec3 {
    let a = positions[tri[0] as usize];
    let b = positions[tri[1] as usize];
    let c = positions[tri[2] as usize];
    let ab = b - a;
    let ac = c - a;
    let n = ab.cross(ac);
    let len = n.length();
    if len < 1e-12 {
        Vec3::new(0.0, 1.0, 0.0)
    } else {
        n / len
    }
}

fn triangle_centroid(positions: &[Vec3], tri: [u32; 3]) -> Vec3 {
    let a = positions[tri[0] as usize];
    let b = positions[tri[1] as usize];
    let c = positions[tri[2] as usize];
    (a + b + c) / 3.0
}

/// Enumerate crossing triangle pairs using the exact predicate the solver's
/// initial-intersection rejection uses, including its incident-triangle
/// exclusion (pairs sharing a vertex are contacts the solver handles, not
/// invalid intersections). Solver-space merged topology means mirror-centre
/// adjacency is excluded naturally. Pairs are returned in deterministic
/// `(a, b)` enumeration order with `a < b`.
pub fn scan_crossing_pairs(positions: &[Vec3], triangles: &[[u32; 3]]) -> Vec<(usize, usize)> {
    let n = triangles.len();
    let mut boxes: Vec<([f64; 3], [f64; 3])> = Vec::with_capacity(n);
    for tri in triangles {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for &v in tri {
            let p = positions[v as usize];
            for (k, c) in [p.x, p.y, p.z].iter().enumerate() {
                min[k] = min[k].min(*c);
                max[k] = max[k].max(*c);
            }
        }
        boxes.push((min, max));
    }
    let mut pairs = Vec::new();
    for a in 0..n {
        let ta = triangles[a];
        for b in (a + 1)..n {
            let tb = triangles[b];
            if ta.iter().any(|v| tb.contains(v)) {
                continue;
            }
            let (amin, amax) = boxes[a];
            let (bmin, bmax) = boxes[b];
            let overlap = (0..3).all(|k| amin[k] <= bmax[k] && bmin[k] <= amax[k]);
            if !overlap {
                continue;
            }
            let pa = [ta[0], ta[1], ta[2]].map(|v| positions[v as usize]);
            let pb = [tb[0], tb[1], tb[2]].map(|v| positions[v as usize]);
            if triangles_intersect(pa, pb).unwrap_or(false) {
                pairs.push((a, b));
            }
        }
    }
    pairs
}

/// Iteratively push crossing triangle pairs apart along the separating
/// normal until no crossings remain or the iteration budget is exhausted.
/// Each iteration displaces both triangles of every crossing pair by half of
/// `step_m` in opposite directions; displaced vertices shared by multiple
/// pairs accumulate every contribution. Small steps repeated are gentler on
/// surrounding cloth than one large correction, because pairs that only
/// barely cross separate within the first iterations while trapped geometry
/// is not violently torn.
pub fn repair_crossings(
    positions: &mut [Vec3],
    triangles: &[[u32; 3]],
    max_iterations: usize,
    step_m: f64,
) -> RepairOutcome {
    let initial = scan_crossing_pairs(positions, triangles);
    let initial_count = initial.len();
    if initial.is_empty() {
        return RepairOutcome {
            initial_pairs: 0,
            final_pairs: 0,
            iterations: 0,
            converged: true,
        };
    }
    let mut iterations = 0usize;
    let mut pairs = initial;
    while iterations < max_iterations && !pairs.is_empty() {
        let mut displacement = vec![Vec3::new(0.0, 0.0, 0.0); positions.len()];
        for &(a, b) in &pairs {
            let ta = triangles[a];
            let tb = triangles[b];
            let mut normal = triangle_normal(positions, ta);
            let direction = triangle_centroid(positions, tb) - triangle_centroid(positions, ta);
            if normal.dot(direction) < 0.0 {
                normal = -normal;
            }
            let half = normal * (step_m * 0.5);
            for &v in &ta {
                displacement[v as usize] -= half;
            }
            for &v in &tb {
                displacement[v as usize] += half;
            }
        }
        for (position, offset) in positions.iter_mut().zip(displacement.iter()) {
            *position += *offset;
        }
        iterations += 1;
        pairs = scan_crossing_pairs(positions, triangles);
    }
    RepairOutcome {
        initial_pairs: initial_count,
        final_pairs: pairs.len(),
        iterations,
        converged: pairs.is_empty(),
    }
}

/// Closest-feature separation between two non-incident triangles: distance
/// and unit direction pointing from triangle `b` toward triangle `a`, using
/// the same vertex-face and edge-edge feature decomposition as the upstream
/// narrowphase. Returns `None` for degenerate geometry.
fn triangle_separation(positions: &[Vec3], ta: [u32; 3], tb: [u32; 3]) -> Option<(f64, Vec3)> {
    let pa = ta.map(|v| positions[v as usize]);
    let pb = tb.map(|v| positions[v as usize]);
    let mut best: Option<(f64, Vec3)> = None;
    let mut consider = |distance: f64, direction: Vec3| {
        if distance.is_finite()
            && best.is_none_or(|(d, _)| distance < d)
            && direction.length_squared() > 0.0
        {
            best = Some((distance, direction));
        }
    };
    // Vertex of a against face of b: delta points from the face toward the
    // vertex, i.e. from b toward a — already the wanted direction.
    for &vertex in &pa {
        if let Some(witness) = closest_triangle(vertex, pb) {
            let delta = vertex - witness.point;
            consider(delta.length(), delta);
        }
    }
    // Vertex of b against face of a: delta points from the face toward the
    // vertex, i.e. from a toward b — negate.
    for &vertex in &pb {
        if let Some(witness) = closest_triangle(vertex, pa) {
            let delta = vertex - witness.point;
            consider(delta.length(), -delta);
        }
    }
    // Edge-edge pairs: weights [1-s, s, t-1, -t] give pointA - pointB, which
    // points from b toward a.
    let edges = |p: [Vec3; 3]| [[p[0], p[1]], [p[1], p[2]], [p[2], p[0]]];
    for ea in edges(pa) {
        for eb in edges(pb) {
            if let Some(witness) = closest_segments(ea, eb) {
                let delta = witness.a - witness.b;
                consider(delta.length(), delta);
            }
        }
    }
    best.map(|(distance, direction)| (distance, direction / direction.length()))
}

/// Enumerate non-incident triangle pairs closer than `target_m`, closest
/// first, with their separation distances and directions. Broadphase uses
/// bounding boxes expanded by the target distance.
pub fn scan_proximity_pairs(
    positions: &[Vec3],
    triangles: &[[u32; 3]],
    target_m: f64,
) -> Vec<(usize, usize, f64, Vec3)> {
    let n = triangles.len();
    let mut boxes: Vec<([f64; 3], [f64; 3])> = Vec::with_capacity(n);
    for tri in triangles {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for &v in tri {
            let p = positions[v as usize];
            for (k, c) in [p.x, p.y, p.z].iter().enumerate() {
                min[k] = min[k].min(*c);
                max[k] = max[k].max(*c);
            }
        }
        boxes.push((min, max));
    }
    let mut pairs = Vec::new();
    for a in 0..n {
        let ta = triangles[a];
        for b in (a + 1)..n {
            let tb = triangles[b];
            if ta.iter().any(|v| tb.contains(v)) {
                continue;
            }
            let (amin, amax) = boxes[a];
            let (bmin, bmax) = boxes[b];
            let overlap =
                (0..3).all(|k| amin[k] - target_m <= bmax[k] && bmin[k] - target_m <= amax[k]);
            if !overlap {
                continue;
            }
            if let Some((distance, direction)) = triangle_separation(positions, ta, tb) {
                if distance < target_m {
                    pairs.push((a, b, distance, direction));
                }
            }
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad_positions() -> Vec<Vec3> {
        // Two triangles forming a unit square in the z=0 plane.
        vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ]
    }

    #[test]
    fn coplanar_separated_triangles_do_not_cross() {
        let positions = quad_positions();
        let triangles = [[0, 1, 2], [0, 2, 3]];
        // The pair shares vertices, so it is incident and excluded.
        assert!(scan_crossing_pairs(&positions, &triangles).is_empty());
    }

    #[test]
    fn piercing_triangle_is_detected() {
        let mut positions = quad_positions();
        // A vertical triangle piercing the square centre.
        positions.push(Vec3::new(0.5, 0.5, -0.5));
        positions.push(Vec3::new(0.5, 0.5, 0.5));
        positions.push(Vec3::new(0.5, 0.9, 0.0));
        let triangles = [[0, 1, 2], [4, 5, 6]];
        let pairs = scan_crossing_pairs(&positions, &triangles);
        assert_eq!(pairs, vec![(0, 1)]);
    }

    #[test]
    fn distant_triangles_do_not_cross() {
        let mut positions = quad_positions();
        positions.push(Vec3::new(10.0, 0.0, 0.0));
        positions.push(Vec3::new(11.0, 0.0, 0.0));
        positions.push(Vec3::new(10.5, 1.0, 0.0));
        let triangles = [[0, 1, 2], [4, 5, 6]];
        assert!(scan_crossing_pairs(&positions, &triangles).is_empty());
    }

    #[test]
    fn repair_separates_a_shallow_crossing() {
        let mut positions = quad_positions();
        // A nearly coplanar triangle barely clipping the square — the shallow
        // crossing shape repair is designed for.
        positions.push(Vec3::new(0.4, 0.4, -0.0005));
        positions.push(Vec3::new(0.6, 0.4, -0.0005));
        positions.push(Vec3::new(0.5, 0.7, 0.0005));
        let triangles = [[0, 1, 2], [4, 5, 6]];
        let outcome = repair_crossings(&mut positions, &triangles, 32, 0.001);
        assert_eq!(outcome.initial_pairs, 1);
        assert!(outcome.converged, "outcome: {outcome:?}");
        assert_eq!(outcome.final_pairs, 0);
    }

    #[test]
    fn clean_input_needs_no_repair() {
        let positions = quad_positions();
        let triangles = [[0, 1, 2], [0, 2, 3]];
        let mut clone = positions.clone();
        let outcome = repair_crossings(&mut clone, &triangles, 32, 0.001);
        assert_eq!(
            outcome,
            RepairOutcome {
                initial_pairs: 0,
                final_pairs: 0,
                iterations: 0,
                converged: true,
            }
        );
    }

    #[test]
    fn repair_is_deterministic() {
        let build = || {
            let mut positions = quad_positions();
            positions.push(Vec3::new(0.4, 0.4, -0.0005));
            positions.push(Vec3::new(0.6, 0.4, -0.0005));
            positions.push(Vec3::new(0.5, 0.7, 0.0005));
            positions
        };
        let triangles = [[0, 1, 2], [4, 5, 6]];
        let mut first = build();
        let mut second = build();
        let outcome_a = repair_crossings(&mut first, &triangles, 32, 0.001);
        let outcome_b = repair_crossings(&mut second, &triangles, 32, 0.001);
        assert_eq!(outcome_a, outcome_b);
        assert_eq!(first, second);
    }
}
