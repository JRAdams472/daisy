//! Self-collision feasibility probe (#33): runs the canonical skirt drape
//! with self_collision disabled/enabled and reports completion, runtime,
//! NaN checks, vertex-count, and output position deltas. Dev scaffolding —
//! deleted or converted to an evidence driver before merge.
use pattern_kernel::api::{perform_drape_work, DrapeWorkRequest};
use pattern_kernel::cloth::ClothMeshOptions;
use pattern_kernel::drape::{DrapeOptions, DrapeSolverSettings};
use pattern_kernel::evaluate::EvaluationOptions;
use std::collections::BTreeMap;

const SKIRT: &str = include_str!("../../../../../data/patterns/skirt.json");

fn request(self_collision: bool) -> DrapeWorkRequest {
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
    drape.fabric.self_collision = self_collision;
    if let Ok(v) = std::env::var("SC_THICKNESS_MM") {
        drape.fabric.contact_thickness_mm = v.parse().expect("thickness");
    }
    drape.solver = DrapeSolverSettings {
        batch_steps: 2000,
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

fn run(self_collision: bool) {
    let start = std::time::Instant::now();
    let response = perform_drape_work(request(self_collision)).expect("drape completes");
    let elapsed = start.elapsed();
    let mut nan_count = 0usize;
    let mut vertex_count = 0usize;
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    for instance in &response.artifact.instances {
        for p in &instance.positions_mm {
            if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
                nan_count += 1;
            }
            min_z = min_z.min(p.z);
            max_z = max_z.max(p.z);
            vertex_count += 1;
        }
    }
    println!(
        "failure={:?} incomplete={:?}",
        response.diagnostics.failure_reason, response.diagnostics.incomplete_reason
    );
    println!(
        "self_collision={} status={:?} wall={:.1}s vertices={} nan={} z-range=[{:.0},{:.0}] final_max_velocity={:.3} steps_incomplete={:?}",
        self_collision,
        response.status,
        elapsed.as_secs_f64(),
        vertex_count,
        nan_count,
        min_z,
        max_z,
        response.diagnostics.final_max_velocity_mm_per_s,
        response.diagnostics.incomplete_reason,
    );
    // Map global triangles 277/360 to instances and report positions
    let targets = [530usize, 1177usize];
    let mut base = 0usize;
    for instance in &response.artifact.instances {
        let count = instance.triangles.len();
        for &t in &targets {
            if t >= base && t < base + count {
                let local = instance.triangles[t - base];
                let pts: Vec<String> = local
                    .iter()
                    .map(|&i| {
                        let p = instance.positions_mm[i];
                        format!("({:.0},{:.0},{:.0})", p.x, p.y, p.z)
                    })
                    .collect();
                println!(
                    "tri {} -> instance {} local {:?} verts {}",
                    t,
                    instance.instance_id,
                    local,
                    pts.join(" ")
                );
            }
        }
        base += count;
    }
    // hash-ish summary of positions for delta comparison
    let mut sum = 0.0f64;
    for instance in &response.artifact.instances {
        for p in &instance.positions_mm {
            sum += p.x * 0.3 + p.y * 0.5 + p.z * 0.7;
        }
    }
    println!(
        "self_collision={} position_checksum={:.6}",
        self_collision, sum
    );
    if let Some(report) = &response.diagnostics.self_collision_report {
        println!("sc_report: {:?}", report);
    }
    println!(
        "status={:?} elapsed={:.1}s",
        response.status,
        elapsed.as_secs_f64()
    );
}

fn main() {
    if std::env::args().any(|a| a == "false") {
        run(false);
    } else {
        run(true);
    }
}
