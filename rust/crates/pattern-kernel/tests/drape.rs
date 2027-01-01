use pattern_kernel::api::{perform_drape_work, DrapeWorkRequest};
use pattern_kernel::cloth::ClothMeshOptions;
use pattern_kernel::drape::{DrapeJobStatus, DrapeOptions, DrapeSolverSettings};
use pattern_kernel::evaluate::EvaluationOptions;
use pattern_schema::PatternDefinition;
use std::collections::BTreeMap;

const BODICE: &str = include_str!("../../../../data/patterns/bodice.json");
const SKIRT: &str = include_str!("../../../../data/patterns/skirt.json");

fn definition(source: &str) -> PatternDefinition {
    serde_json::from_str(source).expect("canonical definition must parse")
}

fn measurements(garment: &str, profile: &str) -> BTreeMap<String, f64> {
    let values: &[(&str, f64)] = match (garment, profile) {
        ("bodice", "size12") => &[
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
        ],
        ("bodice", "large24") => &[
            ("bust", 1240.0),
            ("waist", 1120.0),
            ("hip", 1280.0),
            ("backWaistLength", 435.0),
            ("hipDepth", 220.0),
            ("armscyeDepth", 230.0),
            ("neckSize", 430.0),
            ("shoulder", 132.5),
            ("backWidth", 480.0),
            ("dart", 100.0),
            ("chest", 450.0),
            ("sizeIndex", 24.0),
        ],
        ("skirt", "size12") => &[
            ("waist", 680.0),
            ("hip", 960.0),
            ("hipDepth", 206.0),
            ("skirtLength", 600.0),
        ],
        ("skirt", "large24") => &[
            ("waist", 1120.0),
            ("hip", 1340.0),
            ("hipDepth", 220.0),
            ("skirtLength", 620.0),
        ],
        _ => unreachable!("unknown drape fixture case"),
    };
    values
        .iter()
        .map(|(name, value)| (name.to_string(), *value))
        .collect()
}

fn request_with(
    source: &str,
    measurements: BTreeMap<String, f64>,
    cloth: ClothMeshOptions,
    solver: DrapeSolverSettings,
) -> DrapeWorkRequest {
    DrapeWorkRequest {
        pattern: definition(source),
        evaluation: EvaluationOptions {
            overrides: measurements,
            ..EvaluationOptions::default()
        },
        cloth,
        drape: DrapeOptions {
            solver,
            ..DrapeOptions::default()
        },
        resume: None,
    }
}

#[test]
fn probe_bodice_baseline_strain() {
    let cloth = ClothMeshOptions {
        target_edge_length_mm: 25.0,
        ..ClothMeshOptions::default()
    };
    let solver = DrapeSolverSettings {
        batch_steps: 10,
        ..DrapeSolverSettings::default()
    };
    let response = perform_drape_work(request_with(
        BODICE,
        measurements("bodice", "size12"),
        cloth,
        solver,
    ));
    response.expect("bodice baseline enters the pipeline");
}

#[test]
fn probe_sleeve_garment_initial_state() {
    let cloth = ClothMeshOptions {
        target_edge_length_mm: 25.0,
        ..ClothMeshOptions::default()
    };
    let solver = DrapeSolverSettings {
        batch_steps: 2000,
        max_total_steps: 2000,
        ..DrapeSolverSettings::default()
    };
    let mut request = request_with(BODICE, measurements("bodice", "size12"), cloth, solver);
    request.pattern.ops.push(pattern_schema::OpInvocation {
        kind: "sleeve".to_string(),
        params: serde_json::json!({"sizeIndex": 12}),
    });
    let response = perform_drape_work(request);
    match &response {
        Ok(success) => {
            eprintln!("drape status: {:?}", success.status);
            eprintln!("diagnostics: {:?}", success.diagnostics);
        }
        Err(error) => {
            eprintln!("drape error: {error:?}");
        }
    }
    // Probe stage: the run must at least construct and enter the solver.
    response.expect("sleeve garment enters the drape pipeline");
}

#[test]
fn smoke_skirt_first_batch_progresses_without_failure() {
    let cloth = ClothMeshOptions {
        target_edge_length_mm: 25.0,
        ..ClothMeshOptions::default()
    };
    let solver = DrapeSolverSettings {
        batch_steps: 60,
        ..DrapeSolverSettings::default()
    };
    let start = std::time::Instant::now();
    let response = perform_drape_work(request_with(
        SKIRT,
        measurements("skirt", "size12"),
        cloth,
        solver,
    ))
    .expect("drape work must succeed");
    let elapsed = start.elapsed();
    eprintln!(
        "status={:?} steps={} vertices={} triangles={} stitches={} elapsed={:?}",
        response.status,
        response.state.step_index,
        response.diagnostics.vertex_count,
        response.diagnostics.triangle_count,
        response.diagnostics.stitch_constraint_count,
        elapsed
    );
    eprintln!(
        "initial penetration: count={} max={:.1} mean={:.1}; stitch mismatch max={:.1} mean={:.1}",
        response
            .diagnostics
            .initial_penetration
            .penetrating_vertex_count,
        response.diagnostics.initial_penetration.max_penetration_mm,
        response.diagnostics.initial_penetration.mean_penetration_mm,
        response
            .diagnostics
            .initial_stitch_mismatch
            .max_separation_mm,
        response
            .diagnostics
            .initial_stitch_mismatch
            .mean_separation_mm,
    );
    eprintln!(
        "final penetration: {:?}; stitch sep: {:?}; max vel {:.2} mm/s",
        response.diagnostics.final_penetration,
        response.diagnostics.final_stitch_separation,
        response.diagnostics.final_max_velocity_mm_per_s,
    );
    eprintln!("failure: {:?}", response.diagnostics.failure_reason);
    assert_ne!(response.status, DrapeJobStatus::Failed);
    assert!(response.state.step_index > 0);
    for instance in &response.artifact.instances {
        for position in &instance.positions_mm {
            assert!(position.x.is_finite() && position.y.is_finite() && position.z.is_finite());
        }
    }
}

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn validation_case_full_run() {
    let case = std::env::var("DRAPE_CASE").unwrap_or_else(|_| "skirt:size12".to_string());
    let (garment, profile) = case.split_once(':').expect("case as garment:profile");
    let source = match garment {
        "skirt" => SKIRT,
        "bodice" => BODICE,
        other => panic!("unknown garment {other}"),
    };
    let edge = env_f64("DRAPE_EDGE", 25.0);
    let defaults = DrapeSolverSettings::default();
    let settings = DrapeSolverSettings {
        batch_steps: 200,
        max_total_steps: env_usize("DRAPE_MAX_STEPS", 3600),
        iterations: env_usize("DRAPE_ITERS", defaults.iterations),
        timestep_hz: env_f64("DRAPE_HZ", defaults.timestep_hz),
        persistent_pins_per_instance: env_usize("DRAPE_PINS", 0),
        ..DrapeSolverSettings::default()
    };
    let mut request = request_with(
        source,
        measurements(garment, profile),
        ClothMeshOptions {
            target_edge_length_mm: edge,
            ..ClothMeshOptions::default()
        },
        settings,
    );
    request.drape.fabric.damping = env_f64("DRAPE_DAMPING", request.drape.fabric.damping);
    request.drape.fabric.contact_thickness_mm =
        env_f64("DRAPE_THICKNESS", request.drape.fabric.contact_thickness_mm);
    request.drape.fabric.friction = env_f64("DRAPE_FRICTION", request.drape.fabric.friction);
    let start = std::time::Instant::now();
    let response = loop {
        let response = perform_drape_work(request.clone()).expect("drape work");
        if response.status != DrapeJobStatus::InProgress {
            break response;
        }
        request.resume = Some(response.state);
        if start.elapsed().as_secs() > 600 {
            panic!("case {case} exceeded the 10 minute budget");
        }
    };
    let elapsed = start.elapsed();
    let diag = &response.diagnostics;
    // Waistline ring evidence: vertices with flat y near zero in the rest
    // piece, immune to feature-role contamination.
    let mut waist_z_min = f64::INFINITY;
    let mut waist_z_max = f64::NEG_INFINITY;
    for instance in &response.artifact.instances {
        let expanded =
            pattern_kernel::ops::expand_pattern_ops(&request.pattern, &request.evaluation)
                .expect("expansion");
        let evaluation = pattern_kernel::evaluate::evaluate_pattern(&expanded, &request.evaluation)
            .expect("evaluation");
        let form = pattern_kernel::form::dress_form_from_measurements(&evaluation.parameters)
            .expect("form");
        let cloth_result = pattern_kernel::cloth::generate_cloth_garment(
            &expanded,
            &evaluation,
            &form,
            request.cloth,
        )
        .expect("cloth");
        let piece = cloth_result
            .artifact
            .pieces
            .iter()
            .find(|piece| piece.piece_id == instance.source_piece_id)
            .expect("piece");
        for (index, position) in piece.positions_mm.iter().enumerate() {
            if position.y.abs() < 5.0 {
                waist_z_min = waist_z_min.min(instance.positions_mm[index].z);
                waist_z_max = waist_z_max.max(instance.positions_mm[index].z);
            }
        }
    }
    let sep = diag.final_stitch_separation.as_ref().unwrap();
    let strain = diag.final_strain.as_ref().unwrap();
    let pen = diag.final_penetration.as_ref().unwrap();
    // Persist native request/response JSON for the wasm parity comparison and
    // inspectable-geometry evidence. Requests carry no resume state so the
    // wasm driver can reproduce the run from the same inputs.
    let stem = format!("{garment}-{profile}");
    let evidence_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/drape-evidence");
    let evidence_dir = evidence_dir.as_path();
    std::fs::create_dir_all(evidence_dir).expect("evidence dir");
    let mut request_for_replay = request.clone();
    request_for_replay.resume = None;
    std::fs::write(
        evidence_dir.join(format!("{stem}-request.json")),
        serde_json::to_string(&request_for_replay).expect("request json"),
    )
    .expect("write request");
    std::fs::write(
        evidence_dir.join(format!("{stem}-response.json")),
        serde_json::to_string(&response).expect("response json"),
    )
    .expect("write response");
    // Inspectable geometry: OBJ of the final draped instances.
    let mut obj = String::new();
    let mut vertex_offset = 1usize;
    for instance in &response.artifact.instances {
        obj.push_str(&format!(
            "o {}
",
            instance.instance_id
        ));
        for position in &instance.positions_mm {
            obj.push_str(&format!(
                "v {:.4} {:.4} {:.4}
",
                position.x, position.z, position.y
            ));
        }
        for triangle in &instance.triangles {
            obj.push_str(&format!(
                "f {} {} {}
",
                triangle[0] + vertex_offset,
                triangle[1] + vertex_offset,
                triangle[2] + vertex_offset
            ));
        }
        vertex_offset += instance.positions_mm.len();
    }
    std::fs::write(evidence_dir.join(format!("{stem}-drape.obj")), obj).expect("write obj");
    eprintln!(
        "CASE {case} status={:?} steps={} simtime={:.1}s wall={:.1}s vertices={} triangles={} maxvel={:.2} stitchmax={:.2} stitchp95={:.2} strainmax={:.2} strainp95={:.3} strainmean={:.3} pen_count={} penmax={:.2} waistz {:.0}..{:.0} zmean={:.0}",
        response.status,
        response.state.step_index,
        diag.simulated_seconds,
        elapsed.as_secs_f64(),
        diag.vertex_count,
        diag.triangle_count,
        diag.final_max_velocity_mm_per_s,
        sep.max_separation_mm,
        sep.p95_separation_mm,
        strain.max_strain,
        strain.p95_strain,
        strain.mean_positive_strain,
        pen.penetrating_vertex_count,
        pen.max_penetration_mm,
        waist_z_min,
        waist_z_max,
        response
            .artifact
            .instances
            .iter()
            .flat_map(|i| i.positions_mm.iter())
            .map(|p| p.z)
            .sum::<f64>()
            / diag.vertex_count as f64,
    );
    // Solver invariant assertions: these run in CI for the default case.
    assert!(
        matches!(
            response.status,
            DrapeJobStatus::Equilibrium | DrapeJobStatus::IncompleteStepLimit
        ),
        "validation case must end in equilibrium or a marked incomplete state"
    );
    for instance in &response.artifact.instances {
        for position in &instance.positions_mm {
            assert!(
                position.x.is_finite() && position.y.is_finite() && position.z.is_finite(),
                "NaN positions must never appear in output"
            );
        }
    }
    assert_eq!(
        pen.penetrating_vertex_count, 0,
        "final penetration must be zero within the documented clearance"
    );
    assert!(
        sep.p95_separation_mm < 3.0,
        "bulk stitch separation p95 {:.2} mm exceeds the documented tolerance",
        sep.p95_separation_mm
    );
    assert!(
        strain.p95_excess_mm < 1.5,
        "bulk absolute strain excess p95 {:.3} mm indicates rubbery cloth",
        strain.p95_excess_mm
    );
    assert_eq!(
        response.status,
        DrapeJobStatus::Equilibrium,
        "canonical cases are expected to reach equilibrium within budget"
    );
}

// ---------------------------------------------------------------------------
// Contract tests: determinism, resume equivalence, scheduling.
// ---------------------------------------------------------------------------

fn fast_solver() -> DrapeSolverSettings {
    DrapeSolverSettings {
        batch_steps: 400,
        max_total_steps: 400,
        ..DrapeSolverSettings::default()
    }
}

fn fast_request() -> DrapeWorkRequest {
    request_with(
        SKIRT,
        measurements("skirt", "size12"),
        ClothMeshOptions {
            target_edge_length_mm: 25.0,
            ..ClothMeshOptions::default()
        },
        fast_solver(),
    )
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn repeated_runs_are_bit_deterministic() {
    let first = perform_drape_work(fast_request()).expect("first run");
    let second = perform_drape_work(fast_request()).expect("second run");
    assert_eq!(first.state.cache_key, second.state.cache_key);
    assert_eq!(first.state.positions_mm, second.state.positions_mm);
    assert_eq!(
        first.state.velocities_mm_per_s,
        second.state.velocities_mm_per_s
    );
    assert_eq!(first.state.step_index, second.state.step_index);
}

fn run_chain(batches: usize) -> pattern_kernel::drape::DrapeJobState {
    let mut chained = None;
    for _ in 0..batches {
        let mut request = fast_request();
        request.drape.solver.batch_steps = 100;
        request.resume = chained;
        let response = perform_drape_work(request).expect("resumed batch");
        chained = Some(response.state);
    }
    chained.expect("chain completed")
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn resumed_chain_is_deterministic() {
    // Cancellation/restart contract: resuming from serialized state must be
    // reproducible bit-for-bit, since friction anchors are rebuilt
    // deterministically from the serialized positions and velocities.
    let first = run_chain(4);
    let second = run_chain(4);
    assert_eq!(first.step_index, 400);
    assert_eq!(first.positions_mm, second.positions_mm);
    assert_eq!(first.velocities_mm_per_s, second.velocities_mm_per_s);
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn resumed_chain_stays_within_tolerance_of_single_run() {
    // Friction contact anchors are solver-internal and not serialized, so a
    // resumed run can diverge slightly once contact friction engages. The
    // divergence must stay bounded and small at this stage of dressing.
    let single = perform_drape_work(fast_request()).expect("single run");
    assert_eq!(single.state.step_index, 400);
    let chained = run_chain(4);
    assert_eq!(chained.step_index, 400);
    let mut max_divergence = 0.0_f64;
    for (resumed, uninterrupted) in chained
        .positions_mm
        .iter()
        .zip(single.state.positions_mm.iter())
    {
        let divergence = ((resumed.x - uninterrupted.x).powi(2)
            + (resumed.y - uninterrupted.y).powi(2)
            + (resumed.z - uninterrupted.z).powi(2))
        .sqrt();
        max_divergence = max_divergence.max(divergence);
    }
    assert!(
        max_divergence < 5.0,
        "resume divergence {max_divergence:.3} mm exceeds documented 5 mm tolerance"
    );
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn cache_key_changes_with_fabric_and_measurements() {
    let baseline = perform_drape_work(fast_request()).expect("baseline");
    let mut denser = fast_request();
    denser.drape.fabric.surface_density_gsm = 300.0;
    let denser = perform_drape_work(denser).expect("denser fabric");
    assert_ne!(baseline.state.cache_key, denser.state.cache_key);

    let mut resized = fast_request();
    resized
        .evaluation
        .overrides
        .insert("hip_circumference".to_string(), 1100.0);
    let resized = perform_drape_work(resized).expect("resized");
    assert_ne!(baseline.state.cache_key, resized.state.cache_key);
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn stitch_then_release_schedule_is_reported() {
    let mut request = fast_request();
    request.drape.solver.max_total_steps = 2000;
    request.drape.solver.batch_steps = 2000;
    let response = perform_drape_work(request).expect("response");
    let stages: Vec<pattern_kernel::drape::DrapeStage> = response
        .diagnostics
        .stage_records
        .iter()
        .map(|record| record.stage)
        .collect();
    assert!(stages.contains(&pattern_kernel::drape::DrapeStage::Stitching));
    assert!(stages.contains(&pattern_kernel::drape::DrapeStage::Release));
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn equilibrium_drape_output_is_finite_and_inside_bounds() {
    let response = perform_drape_work(fast_request()).expect("response");
    for instance in &response.artifact.instances {
        for position in &instance.positions_mm {
            assert!(position.x.is_finite() && position.y.is_finite() && position.z.is_finite());
            assert!(position.z > -3000.0, "garment fell implausibly far");
            assert!(position.z < 2000.0);
        }
    }
    let penetration = response
        .diagnostics
        .final_penetration
        .as_ref()
        .expect("penetration diagnostics");
    assert_eq!(penetration.penetrating_vertex_count, 0);
    assert_uv_provenance(&response.artifact);
}

/// #34 render-orientation provenance: the artifact must carry one finite
/// flat-pattern UV per position, a unit-length warp axis, and mirrored
/// instances must share their sibling's source-frame UVs exactly — the UV
/// mapping travels with the cloth so weave appearance mirrors like real
/// mirror-cut fabric rather than reversing unintentionally.
fn assert_uv_provenance(artifact: &pattern_kernel::drape::GarmentDrapeArtifact) {
    for instance in &artifact.instances {
        assert_eq!(
            instance.uvs_mm.len(),
            instance.positions_mm.len(),
            "uv count must match positions for {}",
            instance.instance_id
        );
        for uv in &instance.uvs_mm {
            assert!(uv.x.is_finite() && uv.y.is_finite(), "uvs must be finite");
        }
        let axis_len = (instance.warp_axis_uv.x * instance.warp_axis_uv.x
            + instance.warp_axis_uv.y * instance.warp_axis_uv.y)
            .sqrt();
        assert!(
            (axis_len - 1.0).abs() < 1e-6,
            "warp axis must be unit length, got {axis_len} for {}",
            instance.instance_id
        );
    }
    for instance in &artifact.instances {
        if !instance.mirrored_across_centre {
            continue;
        }
        let sibling = artifact
            .instances
            .iter()
            .find(|other| {
                other.source_piece_id == instance.source_piece_id && !other.mirrored_across_centre
            })
            .expect("mirrored instance must have an unmirrored sibling");
        assert_eq!(
            instance.uvs_mm, sibling.uvs_mm,
            "mirrored UVs must be the unmirrored source-frame UVs"
        );
        assert_eq!(
            instance.warp_axis_uv, sibling.warp_axis_uv,
            "warp axis is a UV-space vector: identical for mirrored pairs"
        );
    }
}

// ---------------------------------------------------------------------------
// Negative-case validation: malformed inputs must fail before solving.
// ---------------------------------------------------------------------------

#[test]
fn negative_invalid_fabric_settings_fail_validation() {
    let base = DrapeOptions::default();
    for (fabric, label) in [
        (
            pattern_kernel::drape::DrapeFabricSettings {
                material: None,
                surface_density_gsm: 0.0,
                ..base.fabric.clone()
            },
            "zero density",
        ),
        (
            pattern_kernel::drape::DrapeFabricSettings {
                material: None,
                surface_density_gsm: f64::NAN,
                ..base.fabric.clone()
            },
            "non-finite density",
        ),
        (
            pattern_kernel::drape::DrapeFabricSettings {
                material: None,
                surface_density_gsm: 10_000.0,
                ..base.fabric.clone()
            },
            "density beyond bound",
        ),
        (
            pattern_kernel::drape::DrapeFabricSettings {
                material: None,
                contact_thickness_mm: -1.0,
                ..base.fabric.clone()
            },
            "negative contact thickness",
        ),
        (
            pattern_kernel::drape::DrapeFabricSettings {
                material: None,
                stretch_compliance: f64::INFINITY,
                ..base.fabric.clone()
            },
            "infinite compliance",
        ),
    ] {
        let mut request = request_with(
            SKIRT,
            measurements("skirt", "size12"),
            ClothMeshOptions::default(),
            DrapeSolverSettings::default(),
        );
        request.drape.fabric = fabric;
        let result = perform_drape_work(request);
        assert!(result.is_err(), "{label} must fail validation");
    }
}

#[test]
fn negative_invalid_solver_settings_fail_validation() {
    for (mutate, label) in [
        (
            (|settings: &mut DrapeSolverSettings| settings.timestep_hz = 0.0)
                as fn(&mut DrapeSolverSettings),
            "zero timestep",
        ),
        (
            |settings: &mut DrapeSolverSettings| settings.iterations = 0,
            "zero iterations",
        ),
        (
            |settings: &mut DrapeSolverSettings| settings.max_total_steps = 0,
            "zero step budget",
        ),
        (
            |settings: &mut DrapeSolverSettings| settings.stitch_gravity_scale = 2.0,
            "gravity scale out of range",
        ),
        (
            |settings: &mut DrapeSolverSettings| settings.attachment_compliance = 0.0,
            "zero attachment compliance",
        ),
    ] {
        let mut solver = DrapeSolverSettings::default();
        mutate(&mut solver);
        let request = request_with(
            SKIRT,
            measurements("skirt", "size12"),
            ClothMeshOptions::default(),
            solver,
        );
        let result = perform_drape_work(request);
        assert!(result.is_err(), "{label} must fail validation");
    }
}

#[test]
fn negative_resume_with_mismatched_cache_key_fails() {
    let solver = DrapeSolverSettings {
        batch_steps: 20,
        max_total_steps: 60,
        ..DrapeSolverSettings::default()
    };
    let request = request_with(
        SKIRT,
        measurements("skirt", "size12"),
        ClothMeshOptions {
            target_edge_length_mm: 25.0,
            ..ClothMeshOptions::default()
        },
        solver,
    );
    let first = perform_drape_work(request.clone()).expect("first batch");
    let mut resumed = request.clone();
    let mut state = first.state.clone();
    state.cache_key = "tampered".to_string();
    resumed.resume = Some(state);
    let result = perform_drape_work(resumed);
    assert!(result.is_err(), "mismatched cache key must fail");
    let error = result.err().map(|e| e.to_string()).unwrap_or_default();
    assert!(
        error.contains("cache key"),
        "error should mention cache key: {error}"
    );
}

#[test]
fn negative_resume_with_wrong_vertex_count_fails() {
    let solver = DrapeSolverSettings {
        batch_steps: 20,
        max_total_steps: 60,
        ..DrapeSolverSettings::default()
    };
    let request = request_with(
        SKIRT,
        measurements("skirt", "size12"),
        ClothMeshOptions {
            target_edge_length_mm: 25.0,
            ..ClothMeshOptions::default()
        },
        solver,
    );
    let first = perform_drape_work(request.clone()).expect("first batch");
    let mut resumed = request;
    let mut state = first.state.clone();
    state.positions_mm.truncate(state.positions_mm.len() - 1);
    resumed.resume = Some(state);
    assert!(perform_drape_work(resumed).is_err());
}

#[test]
fn negative_resume_with_nonfinite_positions_fails() {
    let solver = DrapeSolverSettings {
        batch_steps: 20,
        max_total_steps: 60,
        ..DrapeSolverSettings::default()
    };
    let request = request_with(
        SKIRT,
        measurements("skirt", "size12"),
        ClothMeshOptions {
            target_edge_length_mm: 25.0,
            ..ClothMeshOptions::default()
        },
        solver,
    );
    let first = perform_drape_work(request.clone()).expect("first batch");
    let mut resumed = request;
    let mut state = first.state.clone();
    state.positions_mm[0].x = f64::NAN;
    resumed.resume = Some(state);
    assert!(perform_drape_work(resumed).is_err());
}

#[test]
fn negative_unknown_state_version_fails() {
    let solver = DrapeSolverSettings {
        batch_steps: 20,
        max_total_steps: 60,
        ..DrapeSolverSettings::default()
    };
    let request = request_with(
        SKIRT,
        measurements("skirt", "size12"),
        ClothMeshOptions {
            target_edge_length_mm: 25.0,
            ..ClothMeshOptions::default()
        },
        solver,
    );
    let first = perform_drape_work(request.clone()).expect("first batch");
    let mut resumed = request;
    let mut state = first.state.clone();
    state.state_version = 99;
    resumed.resume = Some(state);
    assert!(perform_drape_work(resumed).is_err());
}

/// Radial protrusion of cloth at a horizontal band: centre-line radius vs
/// flank mean at +-0.22 rad, in millimetres. Positive means the centre line
/// protrudes outward relative to its neighbours - the #58 ridge signature.
fn centre_protrusion_mm(
    artifact: &pattern_kernel::drape::GarmentDrapeArtifact,
    z_centre: f64,
    z_halfwidth: f64,
    target_angle: f64,
) -> Option<f64> {
    let mut ring: Vec<(f64, f64)> = Vec::new();
    for instance in &artifact.instances {
        for position in &instance.positions_mm {
            if (position.z - z_centre).abs() < z_halfwidth {
                let radius = (position.x * position.x + position.y * position.y).sqrt();
                // Angle from the +y axis: front centre is 0, back centre is pi.
                ring.push((position.x.atan2(position.y), radius));
            }
        }
    }
    let near = |target: f64, tolerance: f64| -> Vec<f64> {
        ring.iter()
            .filter(|(angle, _)| {
                let mut d = (angle - target).abs();
                if d > std::f64::consts::PI {
                    d = 2.0 * std::f64::consts::PI - d;
                }
                d < tolerance
            })
            .map(|(_, radius)| *radius)
            .collect()
    };
    let centre = near(target_angle, 0.06);
    let mut flank = near(target_angle + 0.22, 0.06);
    flank.extend(near(target_angle - 0.22, 0.06));
    if centre.is_empty() || flank.is_empty() {
        return None;
    }
    let centre_mean = centre.iter().sum::<f64>() / centre.len() as f64;
    let flank_mean = flank.iter().sum::<f64>() / flank.len() as f64;
    Some(centre_mean - flank_mean)
}

/// Regression coverage for the mirror-centre continuity defect (#58): hoop
/// ease used to concentrate into a sharp vertical ridge at centre front and
/// centre back because no bending hinge could span the mirror line. Pre-fix
/// magnitudes on this exact case were +14.6..+17.1 mm at CF and +5.7..+9.8 mm
/// at CB across bust/mid-torso/waist bands; post-fix they are noise-scale
/// (within +/-2 mm). The 5 mm threshold decisively separates the two.
#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn mirror_centre_lines_show_no_ridge_at_equilibrium() {
    let solver = DrapeSolverSettings {
        batch_steps: 200,
        max_total_steps: 3600,
        ..DrapeSolverSettings::default()
    };
    let mut request = request_with(
        BODICE,
        measurements("bodice", "size12"),
        ClothMeshOptions {
            target_edge_length_mm: 25.0,
            ..ClothMeshOptions::default()
        },
        solver,
    );
    let response = loop {
        let response = perform_drape_work(request.clone()).expect("drape work");
        if response.status != DrapeJobStatus::InProgress {
            break response;
        }
        request.resume = Some(response.state);
    };
    assert_eq!(
        response.status,
        DrapeJobStatus::Equilibrium,
        "bodice:size12 must reach equilibrium, got {:?}",
        response.status
    );
    assert!(
        response.diagnostics.merged_centre_vertex_count > 0,
        "MirrorCentre closure must merge centre vertices in the default configuration"
    );
    for (z_centre, z_halfwidth, label) in [(190.0, 15.0, "bust"), (0.0, 10.0, "waist")] {
        for (target_angle, side) in [(0.0, "front"), (std::f64::consts::PI, "back")] {
            let protrusion =
                centre_protrusion_mm(&response.artifact, z_centre, z_halfwidth, target_angle)
                    .unwrap_or_else(|| panic!("{label} {side}: insufficient vertices in band"));
            assert!(
                protrusion < 5.0,
                "{label} {side}: centre-line protrusion {protrusion:.1} mm exceeds 5 mm - the #58 ridge signature"
            );
        }
    }
}

/// ---- #71 cross-seam bending continuity regression coverage ----
///
/// Stitched seams join pieces that share no mesh topology, so no bending
/// hinge spanned any stitch line and every seam creased sharply at
/// equilibrium. Pre-fix fold-angle minima on this exact case were 30 deg at
/// the shoulders and 77 deg at the side seams (180 deg = flat); with
/// cross-seam hinges they measure 62+ and 106+ deg. The thresholds below
/// sit decisively between the two regimes.
fn test_piece_adjacency(triangles: &[[usize; 3]]) -> std::collections::BTreeMap<usize, Vec<usize>> {
    let mut adjacency: std::collections::BTreeMap<usize, std::collections::BTreeSet<usize>> =
        std::collections::BTreeMap::new();
    for triangle in triangles {
        for edge in [
            (triangle[0], triangle[1]),
            (triangle[1], triangle[2]),
            (triangle[2], triangle[0]),
        ] {
            adjacency.entry(edge.0).or_default().insert(edge.1);
            adjacency.entry(edge.1).or_default().insert(edge.0);
        }
    }
    adjacency
        .into_iter()
        .map(|(vertex, neighbors)| (vertex, neighbors.into_iter().collect()))
        .collect()
}

fn test_interior_neighbor(
    uvs: &[pattern_kernel::geometry::Vec2],
    adjacency: &std::collections::BTreeMap<usize, Vec<usize>>,
    chain: &[usize],
    index: usize,
) -> Option<usize> {
    let vertex = chain[index];
    let neighbors = adjacency.get(&vertex)?;
    let in_chain: std::collections::BTreeSet<usize> = chain.iter().copied().collect();
    let uv = uvs[vertex];
    let prev_uv = index.checked_sub(1).map(|i| uvs[chain[i]]);
    let next_uv = (index + 1 < chain.len()).then(|| uvs[chain[index + 1]]);
    let tangent = match (prev_uv, next_uv) {
        (Some(p), Some(n)) => (n.x - p.x, n.y - p.y),
        (Some(p), None) => (uv.x - p.x, uv.y - p.y),
        (None, Some(n)) => (n.x - uv.x, n.y - uv.y),
        (None, None) => (0.0, 0.0),
    };
    let tangent_len = (tangent.0 * tangent.0 + tangent.1 * tangent.1).sqrt();
    let mut best: Option<(f64, usize)> = None;
    for &neighbor in neighbors {
        if in_chain.contains(&neighbor) {
            continue;
        }
        let delta = (uvs[neighbor].x - uv.x, uvs[neighbor].y - uv.y);
        let depth = if tangent_len > 1e-9 {
            (tangent.0 * delta.1 - tangent.1 * delta.0).abs() / tangent_len
        } else {
            (delta.0 * delta.0 + delta.1 * delta.1).sqrt()
        };
        let dominated = match best {
            Some((best_depth, best_neighbor)) => {
                depth < best_depth - 1e-9
                    || ((depth - best_depth).abs() <= 1e-9 && neighbor >= best_neighbor)
            }
            None => false,
        };
        if best.is_none() || !dominated {
            best = Some((depth, neighbor));
        }
    }
    best.map(|(_, neighbor)| neighbor)
}

/// Fold angle in degrees across one seam segment at equilibrium: 180 means
/// the panels are coplanar (pressed flat), small values are sharp creases.
/// Uses the hinge faces of the fix itself: the seam edge on the A piece with
/// each panel interior neighbor as the opposite vertex.
fn seam_fold_angle_deg(
    a_pos: &[pattern_kernel::form::Vec3],
    b_pos: &[pattern_kernel::form::Vec3],
    a_seam: usize,
    a_next: usize,
    a_interior: usize,
    b_interior: usize,
) -> Option<f64> {
    fn sub(a: pattern_kernel::form::Vec3, b: pattern_kernel::form::Vec3) -> (f64, f64, f64) {
        (a.x - b.x, a.y - b.y, a.z - b.z)
    }
    fn cross(a: (f64, f64, f64), b: (f64, f64, f64)) -> (f64, f64, f64) {
        (
            a.1 * b.2 - a.2 * b.1,
            a.2 * b.0 - a.0 * b.2,
            a.0 * b.1 - a.1 * b.0,
        )
    }
    fn len(a: (f64, f64, f64)) -> f64 {
        (a.0 * a.0 + a.1 * a.1 + a.2 * a.2).sqrt()
    }
    let e0 = a_pos[a_seam];
    let e1 = a_pos[a_next];
    let oa = a_pos[a_interior];
    let ob = b_pos[b_interior];
    // Faces follow the solver hinge convention: (e0, e1, oppA) and
    // (e1, e0, oppB); consistent winding makes flat panels read as parallel
    // normals.
    let n_a = cross(sub(e1, e0), sub(oa, e0));
    let n_b = cross(sub(e0, e1), sub(ob, e1));
    let (la, lb) = (len(n_a), len(n_b));
    if la < 1e-9 || lb < 1e-9 {
        return None;
    }
    let cos = (n_a.0 * n_b.0 + n_a.1 * n_b.1 + n_a.2 * n_b.2) / (la * lb);
    let normal_angle = cos.clamp(-1.0, 1.0).acos().to_degrees();
    Some(180.0 - normal_angle)
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn stitch_lines_show_no_sharp_crease_at_equilibrium() {
    let solver = DrapeSolverSettings {
        batch_steps: 200,
        max_total_steps: 3600,
        ..DrapeSolverSettings::default()
    };
    let measurements = measurements("bodice", "size12");
    let cloth = ClothMeshOptions {
        target_edge_length_mm: 25.0,
        ..ClothMeshOptions::default()
    };
    let mut request = request_with(BODICE, measurements.clone(), cloth, solver);
    let response = loop {
        let response = perform_drape_work(request.clone()).expect("drape work");
        if response.status != DrapeJobStatus::InProgress {
            break response;
        }
        request.resume = Some(response.state);
    };
    assert_eq!(
        response.status,
        DrapeJobStatus::Equilibrium,
        "bodice:size12 must reach equilibrium, got {:?}",
        response.status
    );

    let eval_options = EvaluationOptions {
        overrides: measurements,
        ..EvaluationOptions::default()
    };
    let expanded = pattern_kernel::ops::expand_pattern_ops(&definition(BODICE), &eval_options)
        .expect("expansion");
    let evaluation =
        pattern_kernel::evaluate::evaluate_pattern(&expanded, &eval_options).expect("evaluation");
    let form =
        pattern_kernel::form::dress_form_from_measurements(&evaluation.parameters).expect("form");
    let cloth_artifact =
        pattern_kernel::cloth::generate_cloth_garment(&expanded, &evaluation, &form, cloth)
            .expect("cloth artifact")
            .artifact;

    let mut worst: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    for set in &cloth_artifact.stitch_sets {
        if set.dart_tip_point.is_some() || set.pairs.len() < 2 {
            continue;
        }
        let piece_a = cloth_artifact
            .pieces
            .iter()
            .find(|piece| piece.piece_id == set.a_piece_id)
            .expect("stitch piece a");
        let piece_b = cloth_artifact
            .pieces
            .iter()
            .find(|piece| piece.piece_id == set.b_piece_id)
            .expect("stitch piece b");
        // Measure on the left instances when mirrored, the sole instance
        // otherwise; piece-local vertex order carries into the artifact.
        let instance_a = response
            .artifact
            .instances
            .iter()
            .find(|instance| {
                instance.source_piece_id == set.a_piece_id
                    && matches!(instance.side, pattern_kernel::wrap::PreviewSide::Left)
            })
            .or_else(|| {
                response
                    .artifact
                    .instances
                    .iter()
                    .find(|instance| instance.source_piece_id == set.a_piece_id)
            })
            .expect("draped instance a");
        let instance_b = response
            .artifact
            .instances
            .iter()
            .find(|instance| {
                instance.source_piece_id == set.b_piece_id
                    && matches!(instance.side, pattern_kernel::wrap::PreviewSide::Left)
            })
            .or_else(|| {
                response
                    .artifact
                    .instances
                    .iter()
                    .find(|instance| instance.source_piece_id == set.b_piece_id)
            })
            .expect("draped instance b");
        let a_chain: Vec<usize> = set.pairs.iter().map(|pair| pair.a_vertex).collect();
        let b_chain: Vec<usize> = set.pairs.iter().map(|pair| pair.b_vertex).collect();
        let adjacency_a = test_piece_adjacency(&piece_a.triangles);
        let adjacency_b = test_piece_adjacency(&piece_b.triangles);
        for index in 0..set.pairs.len() - 1 {
            let (Some(ai), Some(bi)) = (
                test_interior_neighbor(&piece_a.uvs_mm, &adjacency_a, &a_chain, index),
                test_interior_neighbor(&piece_b.uvs_mm, &adjacency_b, &b_chain, index),
            ) else {
                continue;
            };
            if let Some(angle) = seam_fold_angle_deg(
                &instance_a.positions_mm,
                &instance_b.positions_mm,
                a_chain[index],
                a_chain[index + 1],
                ai,
                bi,
            ) {
                let label = format!("{}-{}-{}", set.role, set.a_piece_id, set.b_piece_id);
                let entry = worst.entry(label).or_insert(180.0);
                if angle < *entry {
                    *entry = angle;
                }
            }
        }
    }
    assert!(!worst.is_empty(), "expected measurable seam hinges");
    for (seam, angle) in &worst {
        eprintln!("SEAMFOLD {seam} worst={angle:.1}");
    }
    for (seam, angle) in &worst {
        let threshold = if seam.starts_with("Shoulder") {
            45.0
        } else {
            90.0
        };
        assert!(
            *angle >= threshold,
            "{seam}: sharpest seam fold {angle:.1} deg is below {threshold} deg - the #71 crease signature"
        );
    }
}
