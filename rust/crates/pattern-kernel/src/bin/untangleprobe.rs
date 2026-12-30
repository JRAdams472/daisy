//! Untangling feasibility probe (#33): can iterative positional push-apart
//! reduce genuine self-intersections to zero? Tests both the raw wrap
//! (worst case, ~135 crossings) and the end-of-stitching state (~11), and
//! measures convergence, divergence, or oscillation. The answer decides
//! whether activation-time repair is a viable architecture.
use pattern_kernel::api::{perform_drape_work, DrapeWorkRequest, DrapeWorkResponse};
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

struct Mesh {
    positions: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
}

fn extract(response: &DrapeWorkResponse) -> Mesh {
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
    // Solver-semantics vertex unification (mirror-merged centre vertices).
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
    Mesh {
        positions,
        triangles,
    }
}

fn scan(mesh: &Mesh) -> Vec<(usize, usize)> {
    let n = mesh.triangles.len();
    let mut boxes: Vec<([f64; 3], [f64; 3])> = Vec::with_capacity(n);
    for t in &mesh.triangles {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for &v in t {
            let p = mesh.positions[v as usize];
            for (k, c) in [p.x, p.y, p.z].iter().enumerate() {
                min[k] = min[k].min(*c);
                max[k] = max[k].max(*c);
            }
        }
        boxes.push((min, max));
    }
    let mut pairs = Vec::new();
    for a in 0..n {
        for b in (a + 1)..n {
            let ta = mesh.triangles[a];
            let tb = mesh.triangles[b];
            if ta.iter().any(|v| tb.contains(v)) {
                continue;
            }
            let (amin, amax) = boxes[a];
            let (bmin, bmax) = boxes[b];
            let overlap = (0..3).all(|k| amin[k] <= bmax[k] && bmin[k] <= amax[k]);
            if !overlap {
                continue;
            }
            let pa = |i: usize| mesh.positions[ta[i] as usize];
            let pb = |i: usize| mesh.positions[tb[i] as usize];
            if triangles_intersect([pa(0), pa(1), pa(2)], [pb(0), pb(1), pb(2)]).unwrap_or(false) {
                pairs.push((a, b));
            }
        }
    }
    pairs
}

fn centroid(mesh: &Mesh, tri: [u32; 3]) -> Vec3 {
    let a = mesh.positions[tri[0] as usize];
    let b = mesh.positions[tri[1] as usize];
    let c = mesh.positions[tri[2] as usize];
    Vec3::new(
        (a.x + b.x + c.x) / 3.0,
        (a.y + b.y + c.y) / 3.0,
        (a.z + b.z + c.z) / 3.0,
    )
}

fn normal(mesh: &Mesh, tri: [u32; 3]) -> Vec3 {
    let a = mesh.positions[tri[0] as usize];
    let b = mesh.positions[tri[1] as usize];
    let c = mesh.positions[tri[2] as usize];
    let ab = Vec3::new(b.x - a.x, b.y - a.y, b.z - a.z);
    let ac = Vec3::new(c.x - a.x, c.y - a.y, c.z - a.z);
    let n = Vec3::new(
        ab.y * ac.z - ab.z * ac.y,
        ab.z * ac.x - ab.x * ac.z,
        ab.x * ac.y - ab.y * ac.x,
    );
    let len = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt();
    if len < 1e-12 {
        Vec3::new(0.0, 1.0, 0.0)
    } else {
        Vec3::new(n.x / len, n.y / len, n.z / len)
    }
}

/// One push-apart iteration: for each crossing pair, displace both triangles
/// along the normal of the first, half-step each. Returns pair count before
/// the push.
fn push_apart(mesh: &mut Mesh, pairs: &[(usize, usize)], step_m: f64) {
    let mut displacement: Vec<Vec3> = vec![Vec3::new(0.0, 0.0, 0.0); mesh.positions.len()];
    for &(a, b) in pairs {
        let ta = mesh.triangles[a];
        let tb = mesh.triangles[b];
        let mut n = normal(mesh, ta);
        // Orient the separation direction so the centroids move apart.
        let ca = centroid(mesh, ta);
        let cb = centroid(mesh, tb);
        let d = Vec3::new(cb.x - ca.x, cb.y - ca.y, cb.z - ca.z);
        if n.x * d.x + n.y * d.y + n.z * d.z < 0.0 {
            n = Vec3::new(-n.x, -n.y, -n.z);
        }
        for &v in &ta {
            let cur = displacement[v as usize];
            displacement[v as usize] = Vec3::new(
                cur.x - n.x * step_m * 0.5,
                cur.y - n.y * step_m * 0.5,
                cur.z - n.z * step_m * 0.5,
            );
        }
        for &v in &tb {
            let cur = displacement[v as usize];
            displacement[v as usize] = Vec3::new(
                cur.x + n.x * step_m * 0.5,
                cur.y + n.y * step_m * 0.5,
                cur.z + n.z * step_m * 0.5,
            );
        }
    }
    for (i, d) in displacement.iter().enumerate() {
        mesh.positions[i] = Vec3::new(
            mesh.positions[i].x + d.x,
            mesh.positions[i].y + d.y,
            mesh.positions[i].z + d.z,
        );
    }
}

fn untangle(label: &str, mut mesh: Mesh, max_iterations: usize, step_m: f64) {
    let mut counts = Vec::new();
    for iteration in 0..max_iterations {
        let pairs = scan(&mesh);
        counts.push(pairs.len());
        if pairs.is_empty() {
            println!(
                "{label}: CONVERGED to zero crossings in {iteration} iterations (step {:.1}mm); counts: {counts:?}",
                step_m * 1000.0
            );
            return;
        }
        push_apart(&mut mesh, &pairs, step_m);
    }
    let final_pairs = scan(&mesh);
    counts.push(final_pairs.len());
    println!("{label}: did NOT converge in {max_iterations} iterations; counts: {counts:?}");
}

fn main() {
    // Case 1: end-of-stitching state (the realistic activation point).
    let response = perform_drape_work(request(240)).expect("batch");
    let mesh = extract(&response);
    untangle("end-of-stitch-240", mesh, 200, 0.001);

    // Case 2: raw wrap (worst case).
    let response = perform_drape_work(request(1)).expect("batch");
    let mesh = extract(&response);
    untangle("raw-wrap-step-1", mesh, 200, 0.001);
}
