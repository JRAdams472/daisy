//! Reproducible solver benchmark harness (#33). Runs the documented
//! benchmark matrix — canonical garments at documented mesh densities, with
//! self-collision disabled and enabled — and emits machine-readable JSONL
//! plus a markdown summary with hardware notes. Evidence for acceptance
//! bullets 3/4/5/11/15. Deterministic configurations throughout; wall-time
//! numbers are environment-dependent and interpreted through the hardware
//! notes, never as absolute guarantees.
//!
//! Usage: drapebench [filter]  — filter is a substring match on case names,
//! e.g. `drapebench skirt-25` or `drapebench sc` for collision cases only.
use pattern_kernel::api::{perform_drape_work, DrapeWorkRequest};
use pattern_kernel::cloth::ClothMeshOptions;
use pattern_kernel::drape::{DrapeOptions, DrapeSolverSettings};
use pattern_kernel::evaluate::EvaluationOptions;
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

const SKIRT: &str = include_str!("../../../../../data/patterns/skirt.json");
const BODICE: &str = include_str!("../../../../../data/patterns/bodice.json");

/// Counting allocator: reports live/peak/total heap bytes for the benchmark
/// run. Single-threaded solver execution makes this a tight upper bound on
/// solver-owned memory; the counter itself adds no measurable cost.
struct CountingAlloc;
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);
static TOTAL_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = System.alloc(layout);
        if !ptr.is_null() {
            let live = LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
            TOTAL_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn overrides(pattern: &str) -> BTreeMap<String, f64> {
    let entries: &[(&str, f64)] = if pattern == "bodice" {
        &[
            ("bust", 880.0),
            ("waist", 680.0),
            ("hip", 920.0),
            ("backWaistLength", 410.0),
            ("hipDepth", 206.0),
            ("armscyeDepth", 210.0),
            ("neckSize", 370.0),
            ("shoulder", 122.5),
            ("backWidth", 344.0),
            ("dart", 70.0),
            ("chest", 324.0),
            ("sizeIndex", 12.0),
        ]
    } else {
        &[
            ("waist", 680.0),
            ("hip", 960.0),
            ("hipDepth", 206.0),
            ("skirtLength", 600.0),
        ]
    };
    entries
        .iter()
        .map(|(name, value)| (name.to_string(), *value))
        .collect()
}

fn request(
    pattern: &str,
    pattern_json: &str,
    edge_mm: f64,
    self_collision: bool,
) -> DrapeWorkRequest {
    let mut drape = DrapeOptions::default();
    drape.fabric.self_collision = self_collision;
    // crispWoven material preset: realistic 0.5 mm cloth thickness, inside
    // the measured viable self-collision envelope.
    drape.fabric.material_preset = Some("crispWoven".to_string());
    drape.solver = DrapeSolverSettings {
        batch_steps: 2000,
        max_total_steps: 2000,
        collision_work_scale: std::env::var("DB_WORK_SCALE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0),
        ..DrapeSolverSettings::default()
    };
    DrapeWorkRequest {
        pattern: serde_json::from_str(pattern_json).expect("pattern parses"),
        evaluation: EvaluationOptions {
            overrides: overrides(pattern),
            ..EvaluationOptions::default()
        },
        cloth: ClothMeshOptions {
            target_edge_length_mm: edge_mm,
            ..ClothMeshOptions::default()
        },
        drape,
        resume: None,
    }
}

fn run_case(pattern: &str, pattern_json: &str, edge_mm: f64, self_collision: bool) {
    let name = format!(
        "{pattern}-{edge_mm}mm-{}",
        if self_collision { "sc" } else { "base" }
    );
    let filter = std::env::args().nth(1);
    if let Some(filter) = &filter {
        if !filter.is_empty() && !name.contains(filter.as_str()) {
            return;
        }
    }
    LIVE_BYTES.store(0, Ordering::Relaxed);
    PEAK_BYTES.store(0, Ordering::Relaxed);
    TOTAL_BYTES.store(0, Ordering::Relaxed);
    let start = std::time::Instant::now();
    let response = perform_drape_work(request(pattern, pattern_json, edge_mm, self_collision))
        .expect("benchmark case completes");
    let wall = start.elapsed().as_secs_f64();
    let d = &response.diagnostics;
    let (activation, final_crossings) = match &d.self_collision_report {
        Some(report) => (
            report.activation_step.map(|s| s as i64).unwrap_or(-1),
            report.final_crossing_pairs.map(|c| c as i64).unwrap_or(-1),
        ),
        None => (-1, -1),
    };
    let strain = d
        .final_strain
        .as_ref()
        .map(|s| s.p95_strain)
        .unwrap_or(f64::NAN);
    let penetration = d
        .final_penetration
        .as_ref()
        .map(|p| p.max_penetration_mm)
        .unwrap_or(f64::NAN);
    // Positions checksum: a compact determinism/parity comparison handle.
    let mut checksum = 0.0f64;
    for instance in &response.artifact.instances {
        for p in &instance.positions_mm {
            checksum += p.x * 0.3 + p.y * 0.5 + p.z * 0.7;
        }
    }
    let record = serde_json::json!({
        "case": name,
        "pattern": pattern,
        "edge_mm": edge_mm,
        "self_collision": self_collision,
        "status": format!("{:?}", response.status),
        "wall_seconds": (wall * 100.0).round() / 100.0,
        "step_count": response.state.step_index,
        "vertex_count": d.vertex_count,
        "triangle_count": d.triangle_count,
        "peak_heap_bytes": PEAK_BYTES.load(Ordering::Relaxed),
        "total_heap_bytes": TOTAL_BYTES.load(Ordering::Relaxed),
        "max_penetration_mm": penetration,
        "p95_strain": strain,
        "final_max_velocity_mm_per_s": d.final_max_velocity_mm_per_s,
        "activation_step": activation,
        "final_crossing_pairs": final_crossings,
        "failure_reason": d.failure_reason,
        "incomplete_reason": d.incomplete_reason,
        "position_checksum": checksum,
    });
    println!("{record}");
}

fn run_swatch_case(spacing_mm: f64) {
    let name = format!("swatch-{spacing_mm}mm");
    let filter = std::env::args().nth(1);
    if let Some(filter) = &filter {
        if !filter.is_empty() && !name.contains(filter.as_str()) {
            return;
        }
    }
    LIVE_BYTES.store(0, Ordering::Relaxed);
    PEAK_BYTES.store(0, Ordering::Relaxed);
    TOTAL_BYTES.store(0, Ordering::Relaxed);
    let request = pattern_kernel::api::SwatchWorkRequest {
        material: None,
        material_preset: Some("crispWoven".to_string()),
        spec: pattern_kernel::swatch::SwatchSpec {
            spacing_mm,
            ..pattern_kernel::swatch::SwatchSpec::default()
        },
        gravity_scales: vec![0.25, 0.5, 1.0],
    };
    let start = std::time::Instant::now();
    let response =
        pattern_kernel::api::perform_swatch_work(request).expect("swatch case completes");
    let wall = start.elapsed().as_secs_f64();
    let steps = response.tensile.points.len() as u64
        + u64::from(response.bending.steps_to_equilibrium)
        + u64::from(response.settling.steps_to_equilibrium);
    let record = serde_json::json!({
        "case": name,
        "pattern": "synthetic-strip",
        "edge_mm": spacing_mm,
        "self_collision": false,
        "status": if response.settling.converged && response.bending.converged { "Equilibrium" } else { "NotConverged" },
        "wall_seconds": (wall * 100.0).round() / 100.0,
        "step_count": steps,
        "vertex_count": serde_json::Value::Null,
        "triangle_count": serde_json::Value::Null,
        "peak_heap_bytes": PEAK_BYTES.load(Ordering::Relaxed),
        "total_heap_bytes": TOTAL_BYTES.load(Ordering::Relaxed),
        "max_penetration_mm": 0.0,
        "p95_strain": serde_json::Value::Null,
        "final_max_velocity_mm_per_s": response.settling.final_max_velocity_mm_per_s,
        "activation_step": -1,
        "final_crossing_pairs": -1,
        "failure_reason": serde_json::Value::Null,
        "incomplete_reason": serde_json::Value::Null,
        "position_checksum": serde_json::Value::Null,
        "bending_tip_deflection_mm": response.bending.tip_deflection_mm,
        "settling_simulated_seconds": response.settling.simulated_seconds,
    });
    println!("{record}");
}

fn main() {
    eprintln!(
        "hardware-note: bench binary, release profile strongly recommended; record CPU/OS/rustc with the evidence"
    );
    for edge_mm in [50.0, 25.0, 12.5] {
        run_case("skirt", SKIRT, edge_mm, false);
        run_case("skirt", SKIRT, edge_mm, true);
    }
    run_case("bodice", BODICE, 25.0, false);
    run_case("bodice", BODICE, 25.0, true);
    // Synthetic fixtures: controlled rectangular strips across mesh
    // densities, isolating solver scaling from garment topology (#33 bullet
    // 4). Self-contact is not exercised by a hanging strip; garment cases
    // carry the self-collision evidence.
    for spacing_mm in [25.0, 12.5, 6.25] {
        run_swatch_case(spacing_mm);
    }
}
