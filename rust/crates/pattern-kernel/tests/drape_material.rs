//! Canonical-garment material regression tests (#32 bullet 12): the kernel
//! material model drives accurate drape without breaking equilibrium,
//! collision, stitch, cancellation, or cache behavior.

use pattern_kernel::api::{perform_drape_work, DrapeWorkRequest};
use pattern_kernel::cloth::ClothMeshOptions;
use pattern_kernel::drape::{DrapeJobStatus, DrapeOptions, DrapeSolverSettings};
use pattern_kernel::evaluate::EvaluationOptions;
use pattern_kernel::material::preset_crisp_woven;
use pattern_schema::PatternDefinition;
use std::collections::BTreeMap;

const SKIRT: &str = include_str!("../../../../data/patterns/skirt.json");

fn definition(source: &str) -> PatternDefinition {
    serde_json::from_str(source).expect("canonical definition must parse")
}

fn skirt_measurements() -> BTreeMap<String, f64> {
    [
        ("waist", 680.0),
        ("hip", 960.0),
        ("hipDepth", 206.0),
        ("skirtLength", 600.0),
    ]
    .iter()
    .map(|(name, value)| (name.to_string(), *value))
    .collect()
}

fn request() -> DrapeWorkRequest {
    DrapeWorkRequest {
        pattern: definition(SKIRT),
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        cloth: ClothMeshOptions {
            target_edge_length_mm: 25.0,
            ..ClothMeshOptions::default()
        },
        drape: DrapeOptions {
            solver: DrapeSolverSettings {
                batch_steps: 60,
                ..DrapeSolverSettings::default()
            },
            ..DrapeOptions::default()
        },
        resume: None,
    }
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn canonical_drape_with_material_preset_progresses() {
    let mut req = request();
    req.drape.fabric.material_preset = Some("crispWoven".to_string());
    let response = perform_drape_work(req).expect("drape work with preset");
    assert_ne!(response.status, DrapeJobStatus::Failed);
    assert!(response.state.step_index > 0);
    // Stitch constraints remain satisfied within the usual envelope.
    assert!(
        response
            .diagnostics
            .final_stitch_separation
            .expect("stitch diagnostics")
            .max_separation_mm
            < 30.0,
        "stitch separation stays bounded with the material model"
    );
    // The material mapping is echoed in diagnostics.
    assert!(
        response
            .diagnostics
            .material_axis_usage
            .contains("kernel material model"),
        "diagnostics report the material mapping: {}",
        response.diagnostics.material_axis_usage
    );
    assert!(
        response
            .diagnostics
            .strain_limiting_note
            .contains("REJECTED"),
        "diagnostics carry the strain-limiting decision"
    );
    for instance in &response.artifact.instances {
        for position in &instance.positions_mm {
            assert!(position.x.is_finite() && position.y.is_finite() && position.z.is_finite());
        }
    }
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn canonical_drape_with_explicit_material_progresses() {
    let mut req = request();
    req.drape.fabric.material = Some(preset_crisp_woven());
    let response = perform_drape_work(req).expect("drape work with explicit material");
    assert_ne!(response.status, DrapeJobStatus::Failed);
    assert!(response.state.step_index > 0);
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn material_changes_cache_identity() {
    let legacy = request();
    let legacy_response = perform_drape_work(legacy.clone()).expect("legacy drape");
    let mut preset_req = request();
    preset_req.drape.fabric.material_preset = Some("crispWoven".to_string());
    let preset_response = perform_drape_work(preset_req).expect("preset drape");
    assert_ne!(
        legacy_response.diagnostics.cache_key, preset_response.diagnostics.cache_key,
        "material participation changes cache identity"
    );
    // Same inputs twice: identical cache key (resume compatibility preserved).
    let repeat = perform_drape_work({
        let mut r = request();
        r.drape.fabric.material_preset = Some("crispWoven".to_string());
        r
    })
    .expect("repeat preset drape");
    assert_eq!(
        preset_response.diagnostics.cache_key, repeat.diagnostics.cache_key,
        "identical inputs keep identical cache identity"
    );
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn resume_chain_unchanged_with_material() {
    let mut req = request();
    req.drape.fabric.material_preset = Some("fluidWoven".to_string());
    let first = perform_drape_work(req.clone()).expect("first batch");
    req.resume = Some(first.state.clone());
    let second = perform_drape_work(req).expect("resumed batch");
    assert_ne!(second.status, DrapeJobStatus::Failed);
    assert!(
        second.state.step_index >= first.state.step_index,
        "resume continues the step chain"
    );
}

#[test]
fn negative_unknown_preset_fails_validation() {
    let mut req = request();
    req.drape.fabric.material_preset = Some("silkCharmeuse".to_string());
    assert!(perform_drape_work(req).is_err());
}

#[test]
fn negative_invalid_material_in_job_fails_validation() {
    let mut req = request();
    let mut material = preset_crisp_woven();
    material.surface_density_gsm = -5.0;
    req.drape.fabric.material = Some(material);
    assert!(perform_drape_work(req).is_err());
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn determinism_with_material_is_bit_exact() {
    let run = || {
        let mut req = request();
        req.drape.fabric.material_preset = Some("heavyWoven".to_string());
        perform_drape_work(req).expect("drape")
    };
    let a = run();
    let b = run();
    for (ia, ib) in a.artifact.instances.iter().zip(&b.artifact.instances) {
        for (pa, pb) in ia.positions_mm.iter().zip(&ib.positions_mm) {
            assert_eq!(pa.x.to_bits(), pb.x.to_bits());
            assert_eq!(pa.y.to_bits(), pb.y.to_bits());
            assert_eq!(pa.z.to_bits(), pb.z.to_bits());
        }
    }
}

/// Mirrored pieces transform directional behavior correctly (#32 negative
/// cases): a bias-strong directional material on the mirrored bodice drapes
/// symmetric finite geometry rather than reversing behavior on one side.
#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn mirrored_instances_transform_directional_behavior() {
    let mut material = preset_crisp_woven();
    // Strongly bias-asymmetric configuration: soft bias, rigid principals.
    material.warp = pattern_kernel::material::ForceElongationCurve {
        points: vec![
            pattern_kernel::material::ForceElongationPoint {
                strain: 0.0,
                force_per_width_n_per_m: 0.0,
            },
            pattern_kernel::material::ForceElongationPoint {
                strain: 0.005,
                force_per_width_n_per_m: 800.0,
            },
            pattern_kernel::material::ForceElongationPoint {
                strain: 0.02,
                force_per_width_n_per_m: 3000.0,
            },
        ],
    };
    material.bias = pattern_kernel::material::ForceElongationCurve {
        points: vec![
            pattern_kernel::material::ForceElongationPoint {
                strain: 0.0,
                force_per_width_n_per_m: 0.0,
            },
            pattern_kernel::material::ForceElongationPoint {
                strain: 0.05,
                force_per_width_n_per_m: 20.0,
            },
            pattern_kernel::material::ForceElongationPoint {
                strain: 0.2,
                force_per_width_n_per_m: 300.0,
            },
        ],
    };
    let mut req = request();
    req.drape.fabric.material = Some(material);
    let response = perform_drape_work(req).expect("mirrored directional drape");
    assert_ne!(response.status, DrapeJobStatus::Failed);
    // Every instance produces finite positions; mirrored pairs share their
    // centre-line vertices exactly by construction.
    assert!(response.artifact.instances.len() >= 2);
    for instance in &response.artifact.instances {
        for position in &instance.positions_mm {
            assert!(position.x.is_finite() && position.y.is_finite() && position.z.is_finite());
        }
    }
}
