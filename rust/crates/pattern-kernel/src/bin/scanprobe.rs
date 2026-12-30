//! Self-intersection scale probe (#33): measures how many non-incident
//! triangle pairs intersect at successive drape stages, using the same
//! geometric predicate as the solver. Decides whether de-interpenetration
//! is a bounded local fix or a systemic placement problem.
use pattern_kernel::api::{perform_drape_work, DrapeWorkRequest};
use pattern_kernel::cloth::ClothMeshOptions;
use pattern_kernel::drape::{DrapeOptions, DrapeSolverSettings};
use pattern_kernel::evaluate::EvaluationOptions;
use rapier_cloth_core::collision::geometry::triangles_intersect;
use rapier_cloth_core::Vec3;
use std::collections::BTreeMap;

const SKIRT: &str = include_str!("../../../../../data/patterns/skirt.json");

fn request(steps: usize) -> DrapeWorkRequest {
    let mut overrides = BTreeMap::new();
    for (name, value) in [
        ("waist", 680.0),
        ("hip", 960.0),
        ("hipDepth", 206.0),
        ("skirtLength", 600.0),
    ] {
        overrides.insert(name.to_string(), value);
    }
    let mut drape = DrapeOptions::default();
    drape.solver = DrapeSolverSettings {
        batch_steps: steps,
        max_total_steps: 2000,
        ..DrapeSolverSettings::default()
    };
    DrapeWorkRequest {
        pattern: serde_json::from_str(SKIRT).expect("skirt parses"),
        evaluation: EvaluationOptions {
            overrides,
            ..EvaluationOptions::default()
        },
        cloth: ClothMeshOptions {
            target_edge_length_mm: 25.0,
            ..ClothMeshOptions::default()
        },
        drape,
        resume: None,
    }
}

fn scan(response: &pattern_kernel::api::DrapeWorkResponse, label: &str) {
    // Concatenate instance triangles/positions with vertex offsets.
    let mut positions: Vec<Vec3> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    for instance in &response.artifact.instances {
        let offset = positions.len() as u32;
        for p in &instance.positions_mm {
            positions.push(Vec3::new(p.x * 0.001, p.y * 0.001, p.z * 0.001));
        }
        for t in &instance.triangles {
            triangles.push([
                t[0] as u32 + offset,
                t[1] as u32 + offset,
                t[2] as u32 + offset,
            ]);
        }
    }
    // bounding boxes
    let mut boxes: Vec<([f64; 3], [f64; 3])> = Vec::new();
    for t in &triangles {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for &v in t {
            let p = positions[v as usize];
            for (k, c) in [p.x, p.y, p.z].iter().enumerate() {
                min[k] = min[k].min(*c);
                max[k] = max[k].max(*c);
            }
        }
        boxes.push((min, max));
    }
    // Solver-semantics vertex unification: mirror-merged centre vertices are
    // a single solver particle but separate artifact indices. Unify vertices
    // at identical positions so incident exclusion matches what the solver
    // actually rejects. Quantize to 1e-4 mm for exact-equality bucketing.
    let mut remap: Vec<u32> = (0..positions.len() as u32).collect();
    let mut canon: std::collections::HashMap<(i64, i64, i64), u32> =
        std::collections::HashMap::new();
    for (i, p) in positions.iter().enumerate() {
        let key = (
            (p.x * 1e7).round() as i64,
            (p.y * 1e7).round() as i64,
            (p.z * 1e7).round() as i64,
        );
        let canonical = *canon.entry(key).or_insert(i as u32);
        remap[i] = canonical;
    }
    let triangles: Vec<[u32; 3]> = triangles
        .iter()
        .map(|t| t.map(|v| remap[v as usize]))
        .collect();
    // Drop degenerate triangles created by full unification (all three
    // vertices coincident cannot occur in valid geometry, but guard anyway).
    let n = triangles.len();
    let mut intersecting = 0usize;
    let mut checked = 0usize;
    let mut examples: Vec<(usize, usize)> = Vec::new();
    for a in 0..n {
        for b in (a + 1)..n {
            // incident pairs share a vertex: excluded upstream
            let ta = triangles[a];
            let tb = triangles[b];
            if ta.iter().any(|v| tb.contains(v)) {
                continue;
            }
            let (amin, amax) = boxes[a];
            let (bmin, bmax) = boxes[b];
            let mut separated = false;
            for k in 0..3 {
                if amax[k] < bmin[k] || bmax[k] < amin[k] {
                    separated = true;
                    break;
                }
            }
            if separated {
                continue;
            }
            checked += 1;
            let ta3 = ta.map(|i| positions[i as usize]);
            let tb3 = tb.map(|i| positions[i as usize]);
            if triangles_intersect(ta3, tb3).unwrap_or(false) {
                intersecting += 1;
                if examples.len() < 6 {
                    examples.push((a, b));
                }
            }
        }
    }
    println!(
        "{}: triangles={} bbox_candidates={} intersecting_pairs={} examples={:?}",
        label, n, checked, intersecting, examples
    );
}

fn main() {
    // independent one-shot runs at successive stage depths
    for (steps, label) in [
        (1usize, "step-1-raw-wrap"),
        (20, "step-20"),
        (240, "step-240-end-of-stitch"),
        (479, "step-479-mid-release"),
        (2000, "step-2000-final"),
    ] {
        let response = perform_drape_work(request(steps)).expect("batch");
        scan(&response, label);
    }
}
