//! Evidence dump driver (#71): runs the canonical bodice accurate drape with
//! the shipped cross-seam hinge configuration and writes the artifact JSON
//! plus stitch-set correspondence data for the fold-angle/render tooling.
//! The pre-fix baseline artifact was captured at commit d7be5f9 (before the
//! hinge mechanism existed) with the same probe inputs.
use pattern_kernel::api::{
    perform_cloth_work, perform_drape_work, ClothWorkRequest, DrapeWorkRequest,
};
use pattern_kernel::cloth::ClothMeshOptions;
use pattern_kernel::drape::{DrapeOptions, DrapeSolverSettings};
use pattern_kernel::evaluate::EvaluationOptions;
use std::collections::BTreeMap;

const BODICE: &str = include_str!("../../../../../data/patterns/bodice.json");

fn measurements() -> BTreeMap<String, f64> {
    [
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
    .into_iter()
    .map(|(n, v)| (n.to_string(), v))
    .collect()
}

fn main() {
    let out_dir = std::path::Path::new("target/seam-bending-evidence");
    std::fs::create_dir_all(out_dir).expect("out dir");
    let pattern: pattern_schema::PatternDefinition =
        serde_json::from_str(BODICE).expect("bodice parses");
    let evaluation = EvaluationOptions {
        overrides: measurements(),
        ..EvaluationOptions::default()
    };
    let cloth = ClothMeshOptions {
        target_edge_length_mm: 25.0,
        ..ClothMeshOptions::default()
    };
    let drape = DrapeOptions {
        solver: DrapeSolverSettings {
            batch_steps: 2000,
            max_total_steps: 6000,
            ..DrapeSolverSettings::default()
        },
        ..DrapeOptions::default()
    };

    let mut request = DrapeWorkRequest {
        pattern: pattern.clone(),
        evaluation: evaluation.clone(),
        cloth,
        drape,
        resume: None,
    };
    let response = loop {
        let response = perform_drape_work(request.clone()).expect("drape work");
        if response.status != pattern_kernel::drape::DrapeJobStatus::InProgress {
            break response;
        }
        request.resume = Some(response.state);
    };
    println!(
        "drape status={:?} steps={}",
        response.status, response.diagnostics.vertex_count
    );
    std::fs::write(
        out_dir.join("bodice-final-artifact.json"),
        serde_json::to_string(&response.artifact).expect("artifact json"),
    )
    .expect("write artifact");
    std::fs::write(
        out_dir.join("bodice-final-diagnostics.json"),
        serde_json::to_string_pretty(&response.diagnostics).expect("diagnostics json"),
    )
    .expect("write diagnostics");

    let cloth_response = perform_cloth_work(ClothWorkRequest {
        pattern,
        evaluation,
        cloth,
    })
    .expect("cloth work");
    std::fs::write(
        out_dir.join("bodice-cloth-artifact.json"),
        serde_json::to_string(&cloth_response.artifact).expect("cloth json"),
    )
    .expect("write cloth artifact");
    println!("wrote {}", out_dir.display());
}
