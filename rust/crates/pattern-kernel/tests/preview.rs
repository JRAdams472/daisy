use pattern_kernel::api::{
    perform_preview_work, perform_preview_work_json, PreviewWorkRequest, MAX_KERNEL_WORK_JSON_BYTES,
};
use pattern_kernel::assemble::{assemble_garment, PieceRegion, SeamKind};
use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions};
use pattern_kernel::form::Vec3;
use pattern_kernel::wrap::{GarmentPreview, PreviewOptions};
use pattern_schema::PatternDefinition;
use std::collections::BTreeMap;

const BODICE: &str = include_str!("../../../../data/patterns/bodice.json");
const SKIRT: &str = include_str!("../../../../data/patterns/skirt.json");

fn definition(source: &str) -> PatternDefinition {
    serde_json::from_str(source).expect("canonical definition must parse")
}

fn bodice_measurements() -> BTreeMap<String, f64> {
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
    .map(|(name, value)| (name.to_string(), value))
    .collect()
}

fn large_bodice_measurements() -> BTreeMap<String, f64> {
    [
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
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value))
    .collect()
}

fn skirt_measurements() -> BTreeMap<String, f64> {
    [
        ("waist", 680.0),
        ("hip", 960.0),
        ("hipDepth", 206.0),
        ("skirtLength", 600.0),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value))
    .collect()
}

fn large_skirt_measurements() -> BTreeMap<String, f64> {
    [
        ("waist", 1120.0),
        ("hip", 1340.0),
        ("hipDepth", 220.0),
        ("skirtLength", 620.0),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value))
    .collect()
}

fn request(
    source: &str,
    measurements: BTreeMap<String, f64>,
    preview: PreviewOptions,
) -> PreviewWorkRequest {
    PreviewWorkRequest {
        pattern: definition(source),
        evaluation: EvaluationOptions {
            overrides: measurements,
            ..EvaluationOptions::default()
        },
        preview,
    }
}

fn preview(source: &str, measurements: BTreeMap<String, f64>) -> GarmentPreview {
    perform_preview_work(request(source, measurements, PreviewOptions::default()))
        .expect("canonical preview must build")
        .preview
}

fn assembly(
    source: &str,
    measurements: BTreeMap<String, f64>,
) -> pattern_kernel::assemble::GarmentAssembly {
    let pattern = definition(source);
    let evaluation = evaluate_pattern(
        &pattern,
        &EvaluationOptions {
            overrides: measurements,
            ..EvaluationOptions::default()
        },
    )
    .expect("canonical definition must evaluate");
    assemble_garment(&pattern, &evaluation).expect("canonical assembly must build")
}

fn remove_role(pattern: &mut PatternDefinition, role: &str) {
    for point in pattern.points.values_mut() {
        point.roles.retain(|candidate| candidate != role);
    }
    for segment in pattern.segments.values_mut() {
        segment.roles.retain(|candidate| candidate != role);
    }
    for curve in pattern.curves.values_mut() {
        curve.roles.retain(|candidate| candidate != role);
    }
}

fn triangle_area_mm2(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let abz = b.z - a.z;
    let acx = c.x - a.x;
    let acy = c.y - a.y;
    let acz = c.z - a.z;
    let cx = aby * acz - abz * acy;
    let cy = abz * acx - abx * acz;
    let cz = abx * acy - aby * acx;
    0.5 * (cx * cx + cy * cy + cz * cz).sqrt()
}

fn assert_mesh_nondegenerate(preview: &GarmentPreview) {
    for piece in &preview.pieces {
        assert!(!piece.mesh.vertices.is_empty());
        assert!(!piece.mesh.triangles.is_empty());
        for vertex in &piece.mesh.vertices {
            assert!(
                vertex.x.is_finite() && vertex.y.is_finite() && vertex.z.is_finite(),
                "{} has a non-finite vertex",
                piece.instance_id
            );
        }
        for triangle in &piece.mesh.triangles {
            let [a, b, c] = *triangle;
            assert!(a < piece.mesh.vertices.len());
            assert!(b < piece.mesh.vertices.len());
            assert!(c < piece.mesh.vertices.len());
            let area = triangle_area_mm2(
                piece.mesh.vertices[a],
                piece.mesh.vertices[b],
                piece.mesh.vertices[c],
            );
            assert!(
                area > 1e-9,
                "{} has a zero-area triangle {:?}",
                piece.instance_id,
                triangle
            );
        }
    }
}

#[test]
fn skirt_preview_emits_retessellatable_meshes_and_exact_side_topology() {
    let preview = preview(SKIRT, skirt_measurements());
    assert_eq!(preview.pieces.len(), 4);
    assert!(!preview.form.vertices.is_empty());
    assert!(!preview.form.triangles.is_empty());
    assert!(preview
        .pieces
        .iter()
        .all(|piece| piece.parameterization.retessellatable));
    assert!(preview
        .pieces
        .iter()
        .all(|piece| piece.mesh.triangles.len() > 500));
    assert_mesh_nondegenerate(&preview);

    let side_seams = preview
        .topology
        .mated_seams
        .iter()
        .filter(|seam| seam.kind == SeamKind::SideSeam)
        .collect::<Vec<_>>();
    assert_eq!(side_seams.len(), 2);
    for seam in side_seams {
        assert_eq!(seam.correspondence.len(), 32);
        assert!(
            seam.mean_distance_mm < 1e-6,
            "side seam mean distance was {}",
            seam.mean_distance_mm
        );
        assert!(
            seam.max_distance_mm < 1e-6,
            "side seam max distance was {}",
            seam.max_distance_mm
        );
    }
}

#[test]
fn bodice_preview_reports_approximation_contract_and_constraint_diagnostics() {
    let preview = preview(BODICE, bodice_measurements());
    assert_eq!(preview.pieces.len(), 4);
    assert_eq!(preview.topology.mated_seams.len(), 4);
    assert_eq!(
        preview.diagnostics.contract.mode,
        pattern_kernel::wrap::PreviewMode::FastGeometric
    );
    assert_eq!(preview.diagnostics.contract.canonical_units, "mm");
    assert!(preview.diagnostics.contract.approximate_fit_visualization);
    assert!(!preview.diagnostics.contract.cloth_simulation);
    assert_mesh_nondegenerate(&preview);

    for seam in &preview.topology.mated_seams {
        assert_eq!(seam.correspondence.len(), 32);
        assert!(seam.mean_distance_mm < 1e-6);
        assert!(seam.max_distance_mm < 1e-6);
    }

    assert_eq!(preview.diagnostics.seam_constraints.len(), 4);
    let shoulder = preview
        .diagnostics
        .seam_constraints
        .iter()
        .find(|constraint| {
            constraint.kind == SeamKind::Shoulder
                && constraint.side == pattern_kernel::wrap::PreviewSide::Right
        })
        .expect("right shoulder constraint diagnostics");
    assert_eq!(shoulder.sample_count, 32);
    assert!(shoulder.pre_constraint_mean_distance_mm > 50.0);
    assert!(shoulder.pre_constraint_max_distance_mm > 70.0);
    assert!(shoulder.post_constraint_mean_distance_mm < 1e-6);
    assert!(shoulder.post_constraint_max_distance_mm < 1e-6);
    assert!(shoulder.back_mean_correction_mm > 20.0);
    assert!(shoulder.front_mean_correction_mm > 20.0);
    assert!(shoulder.back_max_correction_mm.is_finite());
    assert!(shoulder.front_max_correction_mm.is_finite());

    let side = preview
        .diagnostics
        .seam_constraints
        .iter()
        .find(|constraint| constraint.kind == SeamKind::SideSeam)
        .expect("side seam constraint diagnostics");
    assert_eq!(side.back_mean_correction_mm, 0.0);
    assert_eq!(side.front_mean_correction_mm, 0.0);
    assert!(side.pre_constraint_mean_distance_mm < 1e-6);
    assert!(side.post_constraint_mean_distance_mm < 1e-6);
}

#[test]
fn mirrored_piece_instances_are_exact_opposite_sides() {
    let preview = preview(BODICE, bodice_measurements());
    for region in [PieceRegion::Back, PieceRegion::Front] {
        let right = preview
            .pieces
            .iter()
            .find(|piece| {
                piece.region == region && piece.side == pattern_kernel::wrap::PreviewSide::Right
            })
            .expect("right instance");
        let left = preview
            .pieces
            .iter()
            .find(|piece| {
                piece.region == region && piece.side == pattern_kernel::wrap::PreviewSide::Left
            })
            .expect("left instance");
        assert_eq!(right.mesh.vertices.len(), left.mesh.vertices.len());
        assert_eq!(right.mesh.triangles, left.mesh.triangles);
        for (right_vertex, left_vertex) in right.mesh.vertices.iter().zip(&left.mesh.vertices) {
            assert!(
                (right_vertex.x + left_vertex.x).abs() < 1e-9,
                "x mirror mismatch: {right_vertex:?} vs {left_vertex:?}"
            );
            assert!((right_vertex.y - left_vertex.y).abs() < 1e-9);
            assert!((right_vertex.z - left_vertex.z).abs() < 1e-9);
        }
    }
}

#[test]
fn reversed_front_shoulder_dart_legs_form_a_local_closure_model() {
    let assembly = assembly(BODICE, bodice_measurements());
    let front = assembly
        .pieces
        .iter()
        .find(|piece| piece.region == PieceRegion::Front)
        .expect("front piece must assemble");
    assert_eq!(front.dart_intakes.len(), 1);
    let dart = &front.dart_intakes[0];
    assert!((dart.width_mm - 70.0).abs() < 0.001);
    assert!(dart.root_y_mm.abs() < 0.001);
    assert!((dart.tip_y_mm - 255.0).abs() < 0.001);
    assert_eq!(dart.fold_segment, "front dart fold");
    assert_eq!(dart.fold_midpoint, "Front Dart Mid");
    assert!(dart.fold_midpoint_error_mm < 0.001);

    // At the shoulder root the intake occupies u 65..135 in centre-outward
    // coordinates. Closing it moves fabric outside the dart in by the full 70mm.
    // The intake interior retains at most 0.001mm of numerical width so the
    // rectangular preview mesh does not contain zero-area triangles.
    assert!((front.sewn_u_at(100.0, 0.0) - 65.0).abs() < 0.001);
    assert!((front.sewn_u_at(135.0, 0.0) - 65.0).abs() < 0.001);
    assert!((front.sewn_u_at(205.0, 0.0) - 135.0).abs() < 0.001);
}

#[test]
fn missing_required_roles_and_ambiguous_centre_roles_are_controlled_errors() {
    for role in ["centre-back", "centre-front", "side-seam", "shoulder"] {
        let mut pattern = definition(BODICE);
        remove_role(&mut pattern, role);
        let result = perform_preview_work(PreviewWorkRequest {
            pattern,
            evaluation: EvaluationOptions {
                overrides: bodice_measurements(),
                ..EvaluationOptions::default()
            },
            preview: PreviewOptions::default(),
        });
        assert!(result.is_err(), "removing {role} must fail cleanly");
    }

    let mut duplicated = definition(BODICE);
    let mut copy = duplicated.pieces[0].clone();
    copy.id = "copy-of-back".to_string();
    copy.name = "Copy of Back".to_string();
    duplicated.pieces.push(copy);
    let result = perform_preview_work(PreviewWorkRequest {
        pattern: duplicated,
        evaluation: EvaluationOptions {
            overrides: bodice_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    });
    assert!(result.is_err());
}

#[test]
fn malformed_and_conflicting_dart_metadata_fail_cleanly() {
    let mut missing = definition(SKIRT);
    missing.pieces[0].dart_intakes[0] = "missing dart segment".to_string();
    assert!(perform_preview_work(PreviewWorkRequest {
        pattern: missing,
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    })
    .is_err());

    let mut odd = definition(SKIRT);
    odd.pieces[1].dart_intakes.truncate(1);
    assert!(perform_preview_work(PreviewWorkRequest {
        pattern: odd,
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    })
    .is_err());

    let mut zero_length = definition(SKIRT);
    let segment = zero_length
        .segments
        .get_mut("front dart left leg")
        .expect("canonical dart leg");
    segment.to = segment.from.clone();
    assert!(perform_preview_work(PreviewWorkRequest {
        pattern: zero_length,
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    })
    .is_err());

    let mut missing_fold = definition(SKIRT);
    missing_fold.pieces[1].dart_folds.clear();
    assert!(perform_preview_work(PreviewWorkRequest {
        pattern: missing_fold,
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    })
    .is_err());

    let mut unknown_fold = definition(SKIRT);
    unknown_fold.pieces[1].dart_folds[0] = "missing fold segment".to_string();
    assert!(perform_preview_work(PreviewWorkRequest {
        pattern: unknown_fold,
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    })
    .is_err());

    let mut disconnected_fold = definition(SKIRT);
    disconnected_fold
        .segments
        .get_mut("front dart fold")
        .expect("canonical dart fold")
        .from = "FD Left".to_string();
    assert!(perform_preview_work(PreviewWorkRequest {
        pattern: disconnected_fold,
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    })
    .is_err());

    let mut offcentre_fold = definition(SKIRT);
    offcentre_fold
        .points
        .get_mut("FD Mid")
        .expect("canonical fold midpoint")
        .x = "xf + fd".to_string();
    assert!(perform_preview_work(PreviewWorkRequest {
        pattern: offcentre_fold,
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    })
    .is_err());

    let mut overlapping = definition(SKIRT);
    for (source, target) in [
        ("BD1 Left", "BD2 Left"),
        ("BD1 Right", "BD2 Right"),
        ("BD1 Tip", "BD2 Tip"),
    ] {
        let x = overlapping.points[source].x.clone();
        let y = overlapping.points[source].y.clone();
        let point = overlapping.points.get_mut(target).expect(target);
        point.x = x;
        point.y = y;
    }
    assert!(perform_preview_work(PreviewWorkRequest {
        pattern: overlapping,
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    })
    .is_err());
}

#[test]
fn invalid_measurements_and_excessive_preview_options_are_rejected() {
    for (name, value) in [
        ("waist", f64::NAN),
        ("waist", f64::INFINITY),
        ("waist", 0.0),
        ("waist", -10.0),
        ("waist", 6_000.0),
        ("hipDepth", f64::NAN),
        ("hipDepth", -1.0),
    ] {
        let mut measurements = skirt_measurements();
        measurements.insert(name.to_string(), value);
        assert!(
            perform_preview_work(request(SKIRT, measurements, PreviewOptions::default())).is_err()
        );
    }

    for mutate in [
        (|options: &mut PreviewOptions| options.grid_rows = 1) as fn(&mut PreviewOptions),
        |options| options.grid_rows = 65,
        |options| options.grid_columns = 1,
        |options| options.grid_columns = 65,
        |options| options.seam_samples = 1,
        |options| options.seam_samples = 257,
        |options| options.section_steps = 7,
        |options| options.section_steps = 2049,
        |options| options.form_ring_steps = 7,
        |options| options.form_ring_steps = 257,
        |options| options.shoulder_alignment_radius_mm = f64::NAN,
        |options| options.shoulder_alignment_radius_mm = 0.0,
        |options| options.shoulder_alignment_radius_mm = 501.0,
    ] {
        let mut options = PreviewOptions::default();
        mutate(&mut options);
        assert!(perform_preview_work(request(SKIRT, skirt_measurements(), options)).is_err());
    }
}

#[test]
fn maximum_bounded_tessellation_stays_within_json_payload_limit() {
    let options = PreviewOptions {
        grid_rows: 64,
        grid_columns: 64,
        seam_samples: 256,
        section_steps: 2048,
        form_ring_steps: 256,
        shoulder_alignment_radius_mm: 500.0,
    };
    let work_request = request(BODICE, bodice_measurements(), options);
    let request_json = serde_json::to_string(&work_request).expect("request serializes");
    let response_json = perform_preview_work_json(&request_json)
        .expect("maximum bounded tessellation remains controlled");
    assert!(response_json.len() < MAX_KERNEL_WORK_JSON_BYTES);
}

#[test]
fn extremely_small_profiles_are_bounded_or_controlled_errors() {
    for waist in [1.0, 10.0, 100.0] {
        let mut measurements = skirt_measurements();
        measurements.insert("waist".to_string(), waist);
        let result = perform_preview_work(request(SKIRT, measurements, PreviewOptions::default()));
        if let Ok(response) = result {
            assert!(response
                .preview
                .pieces
                .iter()
                .flat_map(|piece| piece.mesh.vertices.iter())
                .all(|vertex| vertex.x.is_finite()
                    && vertex.y.is_finite()
                    && vertex.z.is_finite()));
        }
    }
}

#[test]
fn pieces_without_canonical_centre_roles_do_not_form_false_assemblies() {
    let mut pattern = definition(BODICE);
    for role in ["centre-back", "centre-front"] {
        remove_role(&mut pattern, role);
    }
    assert!(perform_preview_work(PreviewWorkRequest {
        pattern,
        evaluation: EvaluationOptions {
            overrides: bodice_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    })
    .is_err());
}

#[test]
fn json_boundary_is_bounded_and_rejects_malformed_or_oversized_input() {
    assert!(perform_preview_work_json("not json").is_err());
    let oversized_request = "x".repeat(MAX_KERNEL_WORK_JSON_BYTES + 1);
    assert!(perform_preview_work_json(&oversized_request).is_err());

    let work_request = request(
        BODICE,
        large_bodice_measurements(),
        PreviewOptions::default(),
    );
    let request_json = serde_json::to_string(&work_request).expect("request serializes");
    let response_json = perform_preview_work_json(&request_json).expect("preview response");
    assert!(response_json.len() < MAX_KERNEL_WORK_JSON_BYTES);
    let response: pattern_kernel::api::PreviewWorkResponse =
        serde_json::from_str(&response_json).expect("response parses");
    assert_eq!(response.preview.pieces.len(), 4);
}

#[test]
fn non_canonical_piece_layout_returns_controlled_error() {
    let mut pattern = definition(SKIRT);
    for piece in &mut pattern.pieces {
        piece.boundary.clear();
    }
    let result = perform_preview_work(PreviewWorkRequest {
        pattern,
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        preview: PreviewOptions::default(),
    });
    assert!(result.is_err());
}

#[test]
fn canonical_large_profiles_are_finite_and_constrained() {
    for (source, measurements, expected_seams) in [
        (BODICE, large_bodice_measurements(), 4),
        (SKIRT, large_skirt_measurements(), 2),
    ] {
        let preview = preview(source, measurements);
        assert_mesh_nondegenerate(&preview);
        assert_eq!(preview.topology.mated_seams.len(), expected_seams);
        for seam in &preview.topology.mated_seams {
            assert!(seam.mean_distance_mm < 1e-6);
            assert!(seam.max_distance_mm < 1e-6);
        }
    }
}
