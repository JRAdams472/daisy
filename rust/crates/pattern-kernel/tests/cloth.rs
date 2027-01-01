use pattern_kernel::api::{
    perform_cloth_work, perform_cloth_work_json, ClothWorkRequest, ClothWorkResponse,
    MAX_KERNEL_WORK_JSON_BYTES,
};
use pattern_kernel::cloth::{ClothFeatureStatus, ClothMeshOptions};
use pattern_kernel::evaluate::EvaluationOptions;
use pattern_kernel::form::{dress_form_from_measurements, FormSurfaceRelation, Vec3};
use pattern_kernel::geometry::{dist, len};
use pattern_schema::{EdgeRef, PatternDefinition};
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
        _ => unreachable!("unknown cloth fixture case"),
    };
    values
        .iter()
        .map(|(name, value)| (name.to_string(), *value))
        .collect()
}

fn request_with_options(
    source: &str,
    measurements: BTreeMap<String, f64>,
    cloth: ClothMeshOptions,
) -> ClothWorkRequest {
    ClothWorkRequest {
        pattern: definition(source),
        evaluation: EvaluationOptions {
            overrides: measurements,
            ..EvaluationOptions::default()
        },
        cloth,
    }
}

fn cloth_error(mut pattern: PatternDefinition, garment: &str) -> String {
    perform_cloth_work(ClothWorkRequest {
        pattern: {
            pattern.meta.description = Some("synthetic negative fixture".to_string());
            pattern
        },
        evaluation: EvaluationOptions {
            overrides: measurements(garment, "size12"),
            ..EvaluationOptions::default()
        },
        cloth: ClothMeshOptions::default(),
    })
    .expect_err("negative fixture must fail without a panic or partial mesh")
    .to_string()
}

fn cloth_response(garment: &str, profile: &str) -> ClothWorkResponse {
    let source = match garment {
        "bodice" => BODICE,
        "skirt" => SKIRT,
        _ => unreachable!("unknown garment"),
    };
    perform_cloth_work(request_with_options(
        source,
        measurements(garment, profile),
        ClothMeshOptions::default(),
    ))
    .expect("canonical cloth mesh must build")
}

fn feature<'a>(
    piece: &'a pattern_kernel::cloth::ClothPieceMesh,
    name: &str,
) -> &'a pattern_kernel::cloth::ClothFeatureCoverage {
    piece
        .feature_coverage
        .iter()
        .find(|coverage| coverage.feature == name)
        .unwrap_or_else(|| panic!("{} missing feature coverage {name}", piece.piece_id))
}

#[test]
fn canonical_cloth_meshes_are_nondegenerate_parameterized_and_provenance_complete() {
    for (garment, required_waistline) in [("bodice", false), ("skirt", true)] {
        let response = cloth_response(garment, "size12");
        assert_eq!(response.artifact.canonical_units, "mm");
        assert_eq!(response.artifact.pieces.len(), 2);
        assert_eq!(response.artifact.instances.len(), 4);
        assert!(response.diagnostics.artifact_json_bytes < MAX_KERNEL_WORK_JSON_BYTES);
        assert_eq!(
            response
                .artifact
                .instances
                .iter()
                .filter(|instance| instance.mirrored_across_centre)
                .count(),
            2
        );

        for piece in &response.artifact.pieces {
            let stats = &piece.statistics;
            assert_eq!(stats.vertex_count, piece.positions_mm.len());
            assert_eq!(stats.triangle_count, piece.triangles.len());
            assert_eq!(piece.positions_mm.len(), piece.uvs_mm.len());
            assert_eq!(piece.positions_mm.len(), piece.vertex_provenance.len());
            assert!(!piece.rest_edges.is_empty());
            assert!(piece.rest_edges.iter().any(|edge| edge.boundary));
            assert!(piece
                .rest_edges
                .iter()
                .all(|edge| edge.rest_length_mm.is_finite() && edge.rest_length_mm > 0.0));
            assert_eq!(piece.triangles.len(), piece.triangle_provenance.len());
            assert_eq!(piece.triangles.len(), piece.material_axes.len());
            assert!(stats.vertex_count <= 12_000);
            assert!(stats.triangle_count <= 24_000);
            assert!(stats.min_edge_length_mm > 0.0);
            assert!(stats.min_triangle_area_mm2 > 1e-9);
            assert_eq!(stats.uv_coverage_count, stats.vertex_count);
            assert_eq!(stats.material_axis_coverage_count, stats.triangle_count);

            for (position, uv) in piece.positions_mm.iter().zip(piece.uvs_mm.iter()) {
                assert!(position.x.is_finite() && position.y.is_finite());
                assert_eq!(
                    *position, *uv,
                    "flat cloth rest UVs must be physical mm coordinates"
                );
            }
            for axis in &piece.material_axes {
                assert!(axis.x.is_finite() && axis.y.is_finite());
                assert!(
                    (len(*axis) - 1.0).abs() < 1e-9,
                    "material axis must be normalized"
                );
            }
            for triangle in &piece.triangles {
                assert!(triangle
                    .iter()
                    .all(|index| *index < piece.positions_mm.len()));
                assert_ne!(triangle[0], triangle[1]);
                assert_ne!(triangle[1], triangle[2]);
                assert_ne!(triangle[2], triangle[0]);
            }

            for required in ["side-seam", "hem", "piece-corners", "dart-intakes"] {
                assert_eq!(
                    feature(piece, required).status,
                    ClothFeatureStatus::Covered,
                    "{} must cover {required}",
                    piece.piece_id
                );
                assert!(!feature(piece, required).vertex_indices.is_empty());
            }
            if required_waistline {
                assert_eq!(
                    feature(piece, "waistline").status,
                    ClothFeatureStatus::Covered
                );
            }
            assert_eq!(
                feature(piece, "dart-folds").status,
                ClothFeatureStatus::ConstructionOnly,
                "dart centre-fold lines inside removed openings must be explicit construction metadata"
            );
        }
    }
}

#[test]
fn seam_stitches_cover_full_lengths_and_distribute_ease_by_normalized_arc_length() {
    for garment in ["bodice", "skirt"] {
        let response = cloth_response(garment, "size12");
        let side = response
            .artifact
            .stitch_sets
            .iter()
            .find(|set| set.role == "side-seam")
            .expect("side seam stitch set");
        assert!(side.pairs.len() >= 2);
        assert_eq!(side.pairs.first().unwrap().normalized_position, 0.0);
        assert_eq!(side.pairs.last().unwrap().normalized_position, 1.0);
        for pair in &side.pairs {
            assert!((pair.a_arc_mm - pair.normalized_position * side.a_length_mm).abs() < 1e-8);
            assert!((pair.b_arc_mm - pair.normalized_position * side.b_length_mm).abs() < 1e-8);
            assert_eq!(pair.rest_length_mm, 1.0);
        }
        for pair in side.pairs.windows(2) {
            assert!(pair[1].normalized_position > pair[0].normalized_position);
            assert!(pair[1].a_arc_mm > pair[0].a_arc_mm);
            assert!(pair[1].b_arc_mm > pair[0].b_arc_mm);
        }

        if garment == "bodice" {
            let shoulder = response
                .artifact
                .stitch_sets
                .iter()
                .find(|set| set.role == "shoulder")
                .expect("shoulder stitch set");
            assert!(shoulder.ease_mm.is_finite());
            assert_eq!(shoulder.pairs.first().unwrap().normalized_position, 0.0);
            assert_eq!(shoulder.pairs.last().unwrap().normalized_position, 1.0);
        }
    }
}

#[test]
fn unequal_seam_lengths_are_distributed_by_normalized_arc_length() {
    let mut pattern = definition(SKIRT);
    pattern
        .points
        .get_mut("Front Side Hem")
        .expect("synthetic front side hem")
        .y = "skirtLength + 40".to_string();
    let response = perform_cloth_work(ClothWorkRequest {
        pattern,
        evaluation: EvaluationOptions {
            overrides: measurements("skirt", "size12"),
            ..EvaluationOptions::default()
        },
        cloth: ClothMeshOptions::default(),
    })
    .expect("unequal but valid seam lengths must build");
    let side = response
        .artifact
        .stitch_sets
        .iter()
        .find(|set| set.role == "side-seam")
        .expect("side seam stitch set");
    assert!((side.a_length_mm - side.b_length_mm).abs() > 10.0);
    assert_eq!(side.ease_mm, side.a_length_mm - side.b_length_mm);
    assert_eq!(side.pairs.first().unwrap().normalized_position, 0.0);
    assert_eq!(side.pairs.last().unwrap().normalized_position, 1.0);
    for pair in &side.pairs {
        assert!((pair.a_arc_mm - pair.normalized_position * side.a_length_mm).abs() < 1e-8);
        assert!((pair.b_arc_mm - pair.normalized_position * side.b_length_mm).abs() < 1e-8);
    }
}

#[test]
fn dart_openings_remain_open_and_leg_stitches_are_deterministic() {
    for garment in ["bodice", "skirt"] {
        let response = cloth_response(garment, "size12");
        let dart_sets = response
            .artifact
            .stitch_sets
            .iter()
            .filter(|set| set.role == "dart")
            .collect::<Vec<_>>();
        assert!(!dart_sets.is_empty());
        for set in dart_sets {
            assert_eq!(set.a_piece_id, set.b_piece_id);
            assert!(set.dart_tip_point.is_some());
            assert!(set.pairs.len() >= 2);
            let piece = response
                .artifact
                .pieces
                .iter()
                .find(|piece| piece.piece_id == set.a_piece_id)
                .expect("dart piece");
            let root_pair = set.pairs.last().expect("dart root pair");
            assert_eq!(root_pair.normalized_position, 1.0);
            let root_distance = dist(
                piece.positions_mm[root_pair.a_vertex],
                piece.positions_mm[root_pair.b_vertex],
            );
            assert!(
                root_distance > 5.0,
                "dart root opening was closed or collapsed: {root_distance} mm"
            );
            assert_eq!(root_pair.rest_length_mm, 1.0);
            for pair in &set.pairs {
                assert_ne!(pair.a_vertex, pair.b_vertex);
                assert!(pair.a_vertex < piece.positions_mm.len());
                assert!(pair.b_vertex < piece.positions_mm.len());
                assert!(pair.normalized_position > 0.0);
            }
            for pair in set.pairs.windows(2) {
                assert!(pair[1].normalized_position > pair[0].normalized_position);
            }
        }
    }
}

#[test]
fn cloth_generation_is_deterministic_and_does_not_mutate_source_pattern() {
    let pattern = definition(SKIRT);
    let before = serde_json::to_string(&pattern).unwrap();
    let request = ClothWorkRequest {
        pattern: pattern.clone(),
        evaluation: EvaluationOptions {
            overrides: measurements("skirt", "size12"),
            ..EvaluationOptions::default()
        },
        cloth: ClothMeshOptions::default(),
    };
    let first = perform_cloth_work(request.clone()).expect("first cloth generation");
    let second = perform_cloth_work(request).expect("second cloth generation");
    assert_eq!(
        serde_json::to_string(&first.artifact).unwrap(),
        serde_json::to_string(&second.artifact).unwrap()
    );
    assert_eq!(serde_json::to_string(&pattern).unwrap(), before);
}

#[test]
fn dependency_contract_and_collision_probes_are_validated() {
    let response = cloth_response("bodice", "size12");
    let dependency = &response.diagnostics.dependency_validation;
    assert!(dependency.spade_validated);
    assert!(dependency.rapier_mesh_validated);
    assert!(dependency.rapier_material_axes_validated);
    assert!(dependency.rapier_directional_stretch_scaling_validated);
    assert!(dependency.rapier_hinge_scaling_validated);
    assert!(dependency.rapier_stitch_consumption_validated);
    assert!(dependency
        .independent_shear_support
        .contains("approximated"));

    assert!(response.diagnostics.collision_probes.len() >= 30);
    for probe in &response.diagnostics.collision_probes {
        assert!(probe.result.clearance_mm.is_finite());
        if probe.label.ends_with("inside-centre") {
            assert_eq!(probe.result.relation, FormSurfaceRelation::Inside);
            assert!(probe.result.clearance_mm < 0.0);
        } else if probe.label.ends_with("surface-right") {
            assert_eq!(probe.result.relation, FormSurfaceRelation::OnSurface);
            assert!(probe.result.clearance_mm.abs() <= 1e-7);
        } else if probe.label.ends_with("outside-right") {
            assert_eq!(probe.result.relation, FormSurfaceRelation::Outside);
            assert!(probe.result.clearance_mm > 0.0);
        }
    }
}

#[test]
fn cloth_options_and_missing_cloth_data_fail_with_controlled_validation() {
    let invalid = ClothMeshOptions {
        target_edge_length_mm: 3.0,
        ..ClothMeshOptions::default()
    };
    let error = perform_cloth_work(request_with_options(
        SKIRT,
        measurements("skirt", "size12"),
        invalid,
    ))
    .expect_err("out-of-range target edge length must fail");
    assert!(error.to_string().contains("target edge length"));

    let mut missing_grainline = definition(SKIRT);
    for piece in &mut missing_grainline.pieces {
        piece.grainline = None;
    }
    let error = perform_cloth_work(ClothWorkRequest {
        pattern: missing_grainline,
        evaluation: EvaluationOptions {
            overrides: measurements("skirt", "size12"),
            ..EvaluationOptions::default()
        },
        cloth: ClothMeshOptions::default(),
    })
    .expect_err("missing grainline must fail");
    assert!(error.to_string().contains("grainline"));

    let mut missing_side = definition(SKIRT);
    for point in missing_side.points.values_mut() {
        point.roles.retain(|role| role != "side-seam");
    }
    for segment in missing_side.segments.values_mut() {
        segment.roles.retain(|role| role != "side-seam");
    }
    for curve in missing_side.curves.values_mut() {
        curve.roles.retain(|role| role != "side-seam");
    }
    let error = perform_cloth_work(ClothWorkRequest {
        pattern: missing_side,
        evaluation: EvaluationOptions {
            overrides: measurements("skirt", "size12"),
            ..EvaluationOptions::default()
        },
        cloth: ClothMeshOptions::default(),
    })
    .expect_err("missing seam roles must fail");
    assert!(error.to_string().contains("side-seam") || error.to_string().contains("side seam"));
}

#[test]
fn canonical_cloth_supports_interior_mesh_density_options() {
    for target_edge_length_mm in [10.0, 20.0] {
        let response = perform_cloth_work(request_with_options(
            SKIRT,
            measurements("skirt", "size12"),
            ClothMeshOptions {
                target_edge_length_mm,
                ..ClothMeshOptions::default()
            },
        ))
        .expect("valid cloth mesh density must build");
        for piece in response.artifact.pieces {
            assert!(piece.statistics.vertex_count > 0);
            assert!(piece.statistics.triangle_count > 0);
            assert!(piece.statistics.min_triangle_area_mm2 > 0.0);
        }
    }
}

#[test]
fn tessellation_budget_and_boundary_size_are_bounded() {
    let tight = ClothMeshOptions {
        target_edge_length_mm: 4.0,
        max_output_vertices_per_piece: 256,
        max_triangles_per_piece: 256,
        ..ClothMeshOptions::default()
    };
    let error = perform_cloth_work(request_with_options(
        SKIRT,
        measurements("skirt", "size12"),
        tight,
    ))
    .expect_err("an impossible tessellation budget must fail");
    assert!(
        error.to_string().contains("budget") || error.to_string().contains("exceeds"),
        "unexpected error: {error}"
    );

    let request = request_with_options(
        SKIRT,
        measurements("skirt", "size12"),
        ClothMeshOptions::default(),
    );
    let response_json = perform_cloth_work_json(&serde_json::to_string(&request).unwrap())
        .expect("bounded cloth response");
    assert!(response_json.len() < MAX_KERNEL_WORK_JSON_BYTES);

    let oversized = " ".repeat(MAX_KERNEL_WORK_JSON_BYTES + 1);
    let error = perform_cloth_work_json(&oversized).expect_err("oversized request must fail");
    assert!(error.contains("too large"));

    let mut huge_extent = definition(SKIRT);
    huge_extent
        .points
        .get_mut("CB Hem")
        .expect("synthetic hem point")
        .x = "20000".to_string();
    let error = cloth_error(huge_extent, "skirt");
    assert!(
        error.contains("extent")
            || error.contains("lattice")
            || error.contains("budget")
            || error.contains("exceeding"),
        "unexpected huge-extent error: {error}"
    );

    let mut huge_coordinate = definition(SKIRT);
    huge_coordinate
        .points
        .get_mut("CB Hem")
        .expect("synthetic hem point")
        .x = "2000000".to_string();
    let error = cloth_error(huge_coordinate, "skirt");
    assert!(
        error.contains("coordinate range") || error.contains("non-finite"),
        "unexpected huge-coordinate error: {error}"
    );
}

#[test]
fn collision_query_rejects_nonfinite_points_and_classifies_synthetic_points() {
    let response = cloth_response("skirt", "size12");
    let form = dress_form_from_measurements(&response.evaluation.parameters)
        .expect("dress form must build");
    let error = form
        .collision_query(Vec3::new(f64::NAN, 0.0, 0.0))
        .expect_err("non-finite collision point must fail");
    assert!(error.to_string().contains("finite"));

    let waist = form
        .levels
        .iter()
        .find(|level| level.name == "waist")
        .expect("waist level");
    let section = form.section_at_z(waist.z_mm);
    let inside = form
        .collision_query(Vec3::new(0.0, 0.0, waist.z_mm))
        .expect("inside query");
    let surface = form
        .collision_query(Vec3::new(section.radius_x_mm, 0.0, waist.z_mm))
        .expect("surface query");
    let outside = form
        .collision_query(Vec3::new(section.radius_x_mm + 25.0, 0.0, waist.z_mm))
        .expect("outside query");
    assert_eq!(inside.relation, FormSurfaceRelation::Inside);
    assert_eq!(surface.relation, FormSurfaceRelation::OnSurface);
    assert_eq!(outside.relation, FormSurfaceRelation::Outside);
    assert!(inside.clearance_mm < 0.0);
    assert!(surface.clearance_mm.abs() <= 1e-7);
    assert!(outside.clearance_mm > 0.0);
}

#[test]
fn invalid_boundary_geometry_fails_with_controlled_validation() {
    let mut zero_length = definition(SKIRT);
    let EdgeRef::InlinePoints { points, .. } = &mut zero_length.pieces[0].boundary[0].edge else {
        panic!("skirt boundary fixture should use inline points");
    };
    points[1] = points[0].clone();
    let error = cloth_error(zero_length, "skirt");
    assert!(
        error.contains("zero length")
            || error.contains("duplicated")
            || error.contains("not closed"),
        "unexpected zero-length boundary error: {error}"
    );

    let mut unclosed = definition(SKIRT);
    let EdgeRef::InlinePoints { points, .. } = &mut unclosed.pieces[0].boundary[0].edge else {
        panic!("skirt boundary fixture should use inline points");
    };
    points[1] = "CF Hem".to_string();
    let error = cloth_error(unclosed, "skirt");
    assert!(
        error.contains("unclosed")
            || error.contains("does not close")
            || error.contains("not closed"),
        "unexpected unclosed boundary error: {error}"
    );

    let mut duplicated = definition(SKIRT);
    let waist_mid = duplicated
        .points
        .get("Back Waist Mid")
        .expect("synthetic waist midpoint")
        .clone();
    duplicated
        .points
        .get_mut("Back Side HipMid")
        .expect("synthetic hip midpoint")
        .x = waist_mid.x.clone();
    duplicated
        .points
        .get_mut("Back Side HipMid")
        .expect("synthetic hip midpoint")
        .y = waist_mid.y.clone();
    let error = cloth_error(duplicated, "skirt");
    assert!(
        error.contains("duplicated"),
        "unexpected duplicated boundary error: {error}"
    );

    let mut self_intersecting = definition(SKIRT);
    self_intersecting
        .points
        .get_mut("Back Side Hem")
        .expect("synthetic hem point")
        .x = "-100".to_string();
    let error = cloth_error(self_intersecting, "skirt");
    assert!(
        error.contains("intersecting") || error.contains("crosses"),
        "unexpected self-intersection error: {error}"
    );
}

#[test]
fn nonfinite_geometry_and_degenerate_material_axes_fail_controlled_validation() {
    let mut nonfinite = definition(SKIRT);
    nonfinite
        .points
        .get_mut("CB Waist")
        .expect("synthetic waist point")
        .x = "sqrt(-1)".to_string();
    let error = cloth_error(nonfinite, "skirt");
    assert!(
        error.contains("non-finite") || error.contains("sqrt"),
        "unexpected non-finite geometry error: {error}"
    );

    let mut degenerate_grainline = definition(SKIRT);
    for piece in &mut degenerate_grainline.pieces {
        if let Some(grainline) = &mut piece.grainline {
            grainline.to = grainline.from.clone();
        }
    }
    let error = cloth_error(degenerate_grainline, "skirt");
    assert!(
        error.contains("grainline") && error.contains("degenerate"),
        "unexpected degenerate grainline error: {error}"
    );

    let mut nonfinite_grainline = definition(SKIRT);
    nonfinite_grainline
        .points
        .get_mut("Back Grainline Top")
        .expect("synthetic grainline point")
        .y = "sqrt(-1)".to_string();
    let error = cloth_error(nonfinite_grainline, "skirt");
    assert!(
        error.contains("non-finite") || error.contains("sqrt"),
        "unexpected non-finite grainline error: {error}"
    );
}

#[test]
fn conflicting_or_incomplete_darts_fail_controlled_validation() {
    let mut zero_length = definition(SKIRT);
    let segment = zero_length
        .segments
        .get_mut("back dart 1 left leg")
        .expect("synthetic dart leg");
    segment.to = segment.from.clone();
    let error = cloth_error(zero_length, "skirt");
    assert!(
        error.contains("Dart intake") && (error.contains("identical") || error.contains("zero")),
        "unexpected zero-length dart error: {error}"
    );

    let mut unpaired = definition(SKIRT);
    unpaired.pieces[0].dart_intakes.pop();
    let error = cloth_error(unpaired, "skirt");
    assert!(
        error.contains("dart")
            && (error.contains("odd")
                || error.contains("unpaired")
                || error.contains("conflicting")),
        "unexpected unpaired dart error: {error}"
    );

    let mut missing_fold = definition(SKIRT);
    missing_fold.pieces[0].dart_folds.pop();
    let error = cloth_error(missing_fold, "skirt");
    assert!(
        error.contains("dart") && error.contains("fold"),
        "unexpected missing dart fold error: {error}"
    );
}

#[test]
fn sleeve_piece_meshes_with_intra_piece_underarm_join() {
    let mut request = request_with_options(
        BODICE,
        measurements("bodice", "size12"),
        ClothMeshOptions::default(),
    );
    request.pattern.ops.push(pattern_schema::OpInvocation {
        kind: "sleeve".to_string(),
        params: serde_json::json!({"sizeIndex": 12}),
    });
    let response = perform_cloth_work(request).expect("sleeve garment must mesh");
    let piece_ids = response
        .artifact
        .pieces
        .iter()
        .map(|piece| piece.piece_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        piece_ids.len(),
        3,
        "bodice pieces plus sleeve: {piece_ids:?}"
    );
    let sleeve = response
        .artifact
        .pieces
        .iter()
        .find(|piece| piece.piece_name == "Sleeve")
        .expect("sleeve piece meshes");
    assert_eq!(
        sleeve.region,
        pattern_kernel::assemble::PieceRegion::Component
    );

    // The underarm join stitches the sleeve tube: both endpoints are the
    // sleeve piece itself, and correspondence covers the full ladder.
    let underarm = response
        .artifact
        .stitch_sets
        .iter()
        .find(|set| set.a_piece_id == sleeve.piece_id && set.b_piece_id == sleeve.piece_id)
        .expect("intra-piece underarm stitch set exists");
    assert!(underarm.pairs.len() >= 2);
    assert_eq!(underarm.a_piece_id, underarm.b_piece_id);
    assert!(
        underarm
            .pairs
            .iter()
            .all(|pair| pair.a_vertex != pair.b_vertex),
        "underarm stitches join distinct vertices of the same piece"
    );

    // Mirror-pair instantiation produces both sleeve instances.
    let sleeve_instances = response
        .artifact
        .instances
        .iter()
        .filter(|instance| instance.source_piece_id == sleeve.piece_id)
        .count();
    assert_eq!(sleeve_instances, 2);

    // The armscye ring correspondence stitches the continuous cap to both
    // host halves: one stitch set to the back piece, one to the front.
    let ring_sets = response
        .artifact
        .stitch_sets
        .iter()
        .filter(|set| {
            set.role == "armscye"
                && (set.a_piece_id == sleeve.piece_id || set.b_piece_id == sleeve.piece_id)
        })
        .collect::<Vec<_>>();
    assert_eq!(ring_sets.len(), 2, "cap stitches to back and front halves");
    let other_pieces = ring_sets
        .iter()
        .map(|set| {
            if set.a_piece_id == sleeve.piece_id {
                set.b_piece_id.clone()
            } else {
                set.a_piece_id.clone()
            }
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(other_pieces.len(), 2, "distinct back and front host pieces");
    if std::env::var("DAISY_DEBUG_STITCHES").is_ok() {
        for piece in &response.artifact.pieces {
            let mut min_edge = f64::INFINITY;
            let mut tiny = 0usize;
            for triangle in &piece.triangles {
                for edge in [
                    (triangle[0], triangle[1]),
                    (triangle[1], triangle[2]),
                    (triangle[2], triangle[0]),
                ] {
                    let a = piece.positions_mm[edge.0];
                    let b = piece.positions_mm[edge.1];
                    let length = pattern_kernel::geometry::dist(a, b);
                    min_edge = min_edge.min(length);
                    if length < 1.0 {
                        tiny += 1;
                    }
                }
            }
            eprintln!(
                "piece {} vertices {} min_edge_mm {:.4} tiny_edges {}",
                piece.piece_id,
                piece.positions_mm.len(),
                min_edge,
                tiny
            );
        }
        for set in &response.artifact.stitch_sets {
            eprintln!(
                "set role={} a={} b={} pairs={}",
                set.role,
                set.a_piece_id,
                set.b_piece_id,
                set.pairs.len()
            );
        }
    }
    for set in &ring_sets {
        assert!(
            set.pairs.len() >= 4,
            "ring correspondence spans both segments: {} pairs",
            set.pairs.len()
        );
    }
}

#[test]
fn ambiguous_or_missing_semantic_roles_fail_controlled_validation() {
    // Multi-span ambiguity: adding side-seam roles to the centre-back edge
    // while breaking the true side seam's contiguity leaves the back piece
    // with two disjoint side-seam spans. Pairwise joins require exactly one
    // span per piece, so join formation must reject this as ambiguous rather
    // than guessing which span pairs with the front.
    let mut noncontiguous_side = definition(SKIRT);
    for point_name in ["CB Waist", "CB Hem"] {
        let point = noncontiguous_side
            .points
            .get_mut(point_name)
            .expect("synthetic centre-back point");
        if !point.roles.iter().any(|role| role == "side-seam") {
            point.roles.push("side-seam".to_string());
        }
    }
    for point_name in ["Back Side Hem", "Back Side Waist"] {
        noncontiguous_side
            .points
            .get_mut(point_name)
            .expect("synthetic back side point")
            .roles
            .retain(|role| role != "side-seam");
    }
    let error = cloth_error(noncontiguous_side, "skirt");
    assert!(
        error.contains("ambiguous") || error.contains("non-contiguous"),
        "unexpected ambiguous side-role error: {error}"
    );

    let mut missing_centre = definition(SKIRT);
    for point in missing_centre.points.values_mut() {
        point.roles.retain(|role| role != "centre-back");
    }
    let error = cloth_error(missing_centre, "skirt");
    assert!(
        error.contains("centre-back") || error.contains("No back piece"),
        "unexpected missing centre-role error: {error}"
    );

    let mut one_sided_side_seam = definition(SKIRT);
    for point_name in [
        "Front Side Waist",
        "Front Side HipMid",
        "Front Side Hip",
        "Front Side Hem",
    ] {
        one_sided_side_seam
            .points
            .get_mut(point_name)
            .expect("synthetic front side point")
            .roles
            .retain(|role| role != "side-seam");
    }
    let error = cloth_error(one_sided_side_seam, "skirt");
    assert!(
        error.contains("ambiguous") || error.contains("side-seam"),
        "unexpected one-sided seam error: {error}"
    );
}

#[test]
fn collision_queries_interpolate_levels_and_reject_degenerate_form_extents() {
    let response = cloth_response("skirt", "size12");
    let form = dress_form_from_measurements(&response.evaluation.parameters)
        .expect("dress form must build");
    let waist = form
        .levels
        .iter()
        .find(|level| level.name == "waist")
        .expect("waist level");
    let hip = form
        .levels
        .iter()
        .find(|level| level.name == "hip")
        .expect("hip level");
    let midpoint_z = (waist.z_mm + hip.z_mm) / 2.0;
    let midpoint_section = form.section_at_z(midpoint_z);
    assert!(midpoint_section.circumference_mm > waist.circumference_mm);
    assert!(midpoint_section.circumference_mm < hip.circumference_mm);
    let midpoint_inside = form
        .collision_query(Vec3::new(0.0, 0.0, midpoint_z))
        .expect("interpolated inside query");
    let midpoint_surface = form
        .collision_query(Vec3::new(midpoint_section.radius_x_mm, 0.0, midpoint_z))
        .expect("interpolated surface query");
    assert_eq!(midpoint_inside.relation, FormSurfaceRelation::Inside);
    assert_eq!(midpoint_surface.relation, FormSurfaceRelation::OnSurface);
    assert!(midpoint_inside.clearance_mm.is_finite());
    assert!(midpoint_surface.clearance_mm.abs() <= 1e-7);

    let mut degenerate = form.clone();
    degenerate.levels.truncate(1);
    let error = degenerate
        .collision_query(Vec3::new(0.0, 0.0, 0.0))
        .expect_err("a single-level form must not produce a collision result");
    assert!(error.to_string().contains("vertical extent"));

    let mut unordered = form.clone();
    unordered.levels.swap(0, 1);
    let error = unordered
        .collision_query(Vec3::new(0.0, 0.0, 0.0))
        .expect_err("unordered form levels must fail controlled validation");
    assert!(error.to_string().contains("strictly ordered"));

    let mut invalid_ratio = form.clone();
    invalid_ratio.depth_to_width_ratio = f64::NAN;
    let error = invalid_ratio
        .collision_query(Vec3::new(0.0, 0.0, 0.0))
        .expect_err("non-finite form ratio must fail controlled validation");
    assert!(error.to_string().contains("depth-to-width ratio"));
}
