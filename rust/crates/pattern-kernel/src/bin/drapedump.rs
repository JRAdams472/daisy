//! Evidence dump driver (#33 before/after): runs the canonical skirt with
//! and without self-collision and writes the artifact JSON plus the
//! solver-verified crossing pairs for render comparison.
use pattern_kernel::api::{perform_drape_work, DrapeWorkRequest};
use pattern_kernel::cloth::ClothMeshOptions;
use pattern_kernel::drape::{DrapeOptions, DrapeSolverSettings};
use pattern_kernel::evaluate::EvaluationOptions;
use std::collections::BTreeMap;

const SKIRT: &str = include_str!("../../../../../data/patterns/skirt.json");

fn request(self_collision: bool) -> DrapeWorkRequest {
    let mut drape = DrapeOptions::default();
    drape.fabric.self_collision = self_collision;
    drape.fabric.material_preset = Some("crispWoven".to_string());
    drape.solver = DrapeSolverSettings {
        batch_steps: 2000,
        max_total_steps: 2000,
        ..DrapeSolverSettings::default()
    };
    DrapeWorkRequest {
        pattern: serde_json::from_str(SKIRT).expect("skirt parses"),
        evaluation: EvaluationOptions {
            overrides: [
                ("waist", 680.0),
                ("hip", 960.0),
                ("hipDepth", 206.0),
                ("skirtLength", 600.0),
            ]
            .into_iter()
            .map(|(n, v)| (n.to_string(), v))
            .collect::<BTreeMap<String, f64>>(),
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

fn main() {
    let out_dir = std::path::Path::new("target/sc-evidence");
    std::fs::create_dir_all(out_dir).expect("out dir");
    for (label, sc) in [("base", false), ("sc", true)] {
        let response = perform_drape_work(request(sc)).expect("run completes");
        std::fs::write(
            out_dir.join(format!("skirt-{label}-artifact.json")),
            serde_json::to_string(&response.artifact).expect("artifact json"),
        )
        .expect("write artifact");
        let report = response.diagnostics.self_collision_report;
        eprintln!(
            "{label}: status={:?} steps={} report={report:?}",
            response.status, response.state.step_index
        );
    }
    eprintln!("dump complete");
}
