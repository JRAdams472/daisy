mod support;

use pattern_kernel::evaluate::{
    evaluate_pattern, validate_definition, EvaluationOptions, UnitSystem,
};
use pattern_kernel::geometry::catmull_rom_to_cubics;
use pattern_kernel::pieces::{
    compute_seam_allowance_boundary, piece_boundary_polygon, piece_centroid, validate_piece_closure,
};
use pattern_schema::{EdgeRef, PatternDefinition, Point};
use support::{
    assert_vec2_close, compare_cubics, compare_vec2_array, parse_oracle, vec2_json, Oracle,
};

const SKIRT: &str = include_str!("../../../../data/patterns/skirt.json");
const BODICE: &str = include_str!("../../../../data/patterns/bodice.json");
const TROUSER: &str = include_str!("../../../../data/patterns/trouser.json");
const SKIRT_ORACLE: &str = include_str!("fixtures/skirt-size12-metric.json");
const PETITE_SKIRT_ORACLE: &str = include_str!("fixtures/skirt-petite-metric.json");
const BODICE_ORACLE: &str = include_str!("fixtures/bodice-size12-metric.json");
const BODICE_IMPERIAL_ORACLE: &str = include_str!("fixtures/bodice-size12-imperial.json");
const TROUSER_ORACLE: &str = include_str!("fixtures/trouser-size12-metric.json");

fn same_endpoints(a_from: &str, a_to: &str, b_from: &str, b_to: &str) -> bool {
    (a_from == b_from && a_to == b_to) || (a_from == b_to && a_to == b_from)
}

fn same_point_sequence(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && (a.iter().zip(b).all(|(left, right)| left == right)
            || a.iter()
                .zip(b.iter().rev())
                .all(|(left, right)| left == right))
}

fn canonical_layer_name(layer: &str) -> &str {
    layer.strip_prefix("layer-").unwrap_or(layer)
}

fn canonical_segment_name<'a>(
    canonical: &'a PatternDefinition,
    oracle: &PatternDefinition,
    oracle_name: &str,
) -> &'a str {
    let oracle_segment = oracle
        .segments
        .get(oracle_name)
        .unwrap_or_else(|| panic!("oracle segment {oracle_name} is missing"));
    let oracle_layer = canonical_layer_name(&oracle_segment.layer);
    let matches = canonical
        .segments
        .iter()
        .filter(|(_, segment)| {
            segment.layer == oracle_layer
                && same_endpoints(
                    &segment.from,
                    &segment.to,
                    &oracle_segment.from,
                    &oracle_segment.to,
                )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        matches.len(),
        1,
        "oracle segment {oracle_name} must map to exactly one canonical segment"
    );
    matches[0].0.as_str()
}

fn canonical_curve_name<'a>(
    canonical: &'a PatternDefinition,
    oracle: &PatternDefinition,
    oracle_name: &str,
) -> &'a str {
    let oracle_curve = oracle
        .curves
        .get(oracle_name)
        .unwrap_or_else(|| panic!("oracle curve {oracle_name} is missing"));
    let oracle_layer = canonical_layer_name(&oracle_curve.layer);
    let matches = canonical
        .curves
        .iter()
        .filter(|(_, curve)| {
            curve.layer == oracle_layer
                && same_point_sequence(&curve.through, &oracle_curve.through)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        matches.len(),
        1,
        "oracle curve {oracle_name} must map to exactly one canonical curve"
    );
    matches[0].0.as_str()
}

fn canonical_entity_name<'a>(
    canonical: &'a PatternDefinition,
    oracle: &PatternDefinition,
    oracle_name: &str,
) -> &'a str {
    if oracle.segments.contains_key(oracle_name) {
        canonical_segment_name(canonical, oracle, oracle_name)
    } else if oracle.curves.contains_key(oracle_name) {
        canonical_curve_name(canonical, oracle, oracle_name)
    } else {
        panic!("oracle entity {oracle_name} is neither a segment nor a curve")
    }
}

fn inline_edge_parts(edge: &EdgeRef) -> (&[String], Option<f64>) {
    match edge {
        EdgeRef::InlinePoints {
            points, tension, ..
        } => (points, *tension),
        EdgeRef::Segment { .. } | EdgeRef::Curve { .. } => {
            panic!("canonical piece boundaries must use ordered inline spans")
        }
    }
}

fn evaluate_canonical(
    canonical: &PatternDefinition,
    oracle: &Oracle,
) -> pattern_kernel::evaluate::Evaluation {
    evaluate_pattern(
        canonical,
        &EvaluationOptions {
            units: oracle.units,
            overrides: oracle.measurements.clone(),
            ..EvaluationOptions::default()
        },
    )
    .unwrap_or_else(|error| panic!("{} failed to evaluate: {error}", oracle.name))
}

fn check_canonical(canonical_source: &str, oracle_source: &str) {
    let canonical: PatternDefinition =
        serde_json::from_str(canonical_source).expect("canonical definition must deserialize");
    validate_definition(&canonical).expect("canonical definition must validate");
    let oracle = parse_oracle(oracle_source);
    let evaluation = evaluate_canonical(&canonical, &oracle);

    assert_eq!(
        evaluation.points.len(),
        oracle.expected_points.len(),
        "{} point count mismatch",
        oracle.name
    );
    for (name, expected) in &oracle.expected_points {
        let actual = evaluation
            .points
            .get(name)
            .unwrap_or_else(|| panic!("{} missing evaluated point {name}", oracle.name));
        assert_vec2_close(
            &format!("{} point {name}", oracle.name),
            *actual,
            *expected,
            oracle.tolerance_mm,
        );
    }

    let expected_curves = oracle.raw["expectedCurves"]
        .as_object()
        .expect("expectedCurves object");
    assert_eq!(
        canonical.curves.len(),
        expected_curves.len(),
        "{} curve count mismatch",
        oracle.name
    );
    for (oracle_id, oracle_curve) in &oracle.definition.curves {
        let canonical_name = canonical_curve_name(&canonical, &oracle.definition, oracle_id);
        let canonical_curve = &canonical.curves[canonical_name];
        assert_eq!(
            canonical_curve.tension, oracle_curve.tension,
            "{} curve {canonical_name} tension mismatch",
            oracle.name
        );
        let through = canonical_curve
            .through
            .iter()
            .map(|point| {
                *evaluation
                    .points
                    .get(point)
                    .unwrap_or_else(|| panic!("{} missing curve point {point}", oracle.name))
            })
            .collect::<Vec<_>>();
        let actual =
            catmull_rom_to_cubics(&through, canonical_curve.tension).unwrap_or_else(|error| {
                panic!("{} curve {canonical_name} failed: {error}", oracle.name)
            });
        compare_cubics(
            &format!("{} curve {canonical_name}", oracle.name),
            &actual,
            expected_curves[oracle_id]["cubics"]
                .as_array()
                .expect("curve oracle cubics"),
            oracle.tolerance_mm,
        );
    }

    let mut length_definition = canonical.clone();
    let mut length_probes = Vec::new();
    let probe_layer = length_definition.layers[0].id.clone();
    for (oracle_entity, spans) in oracle.raw["expectedLengths"]
        .as_object()
        .expect("expectedLengths object")
    {
        let canonical_entity = canonical_entity_name(&canonical, &oracle.definition, oracle_entity);
        for span in spans.as_array().expect("length oracle spans") {
            let from = span["from"].as_str().expect("length from point");
            let to = span["to"].as_str().expect("length to point");
            let probe = format!("__len oracle {oracle_entity} {from} {to}");
            length_definition.points.insert(
                probe.clone(),
                Point {
                    layer: probe_layer.clone(),
                    x: format!("len(\"{canonical_entity}\", \"{from}\", \"{to}\")"),
                    y: "0".to_string(),
                    roles: vec![],
                },
            );
            length_probes.push((
                probe,
                span["lengthMm"].as_f64().expect("length oracle value"),
                format!("{} length {canonical_entity} {from}->{to}", oracle.name),
            ));
        }
    }
    let length_evaluation = evaluate_pattern(
        &length_definition,
        &EvaluationOptions {
            units: oracle.units,
            overrides: oracle.measurements.clone(),
            ..EvaluationOptions::default()
        },
    )
    .unwrap_or_else(|error| panic!("{} length probes failed: {error}", oracle.name));
    for (probe, expected, context) in length_probes {
        let actual = length_evaluation.points[probe.as_str()].x;
        assert!(
            (actual - expected).abs() <= oracle.tolerance_mm,
            "{context}: expected {expected}, got {actual}"
        );
    }

    let expected_pieces = oracle.raw["expectedPieces"]
        .as_object()
        .expect("expectedPieces object");
    assert_eq!(
        canonical.pieces.len(),
        expected_pieces.len(),
        "{} piece count mismatch",
        oracle.name
    );
    for piece in &canonical.pieces {
        let oracle_piece = oracle
            .definition
            .pieces
            .iter()
            .find(|candidate| candidate.id == piece.id)
            .unwrap_or_else(|| panic!("{} missing oracle piece {}", oracle.name, piece.id));
        assert_eq!(piece.name, oracle_piece.name);
        assert_eq!(piece.cut_quantity, oracle_piece.cut_quantity);
        assert_eq!(piece.mirror_pair, oracle_piece.mirror_pair);
        assert_eq!(piece.grainline, oracle_piece.grainline);
        assert_eq!(piece.notches, oracle_piece.notches);
        assert_eq!(piece.drill_holes, oracle_piece.drill_holes);
        assert_eq!(piece.boundary.len(), oracle_piece.boundary.len());
        for (index, (actual_edge, oracle_edge)) in piece
            .boundary
            .iter()
            .zip(&oracle_piece.boundary)
            .enumerate()
        {
            assert_eq!(
                actual_edge.allowance_mm, oracle_edge.allowance_mm,
                "{} piece {} boundary {index} allowance mismatch",
                oracle.name, piece.id
            );
            let (actual_points, actual_tension) = inline_edge_parts(&actual_edge.edge);
            let (oracle_points, oracle_tension) = inline_edge_parts(&oracle_edge.edge);
            assert_eq!(
                actual_points, oracle_points,
                "{} piece {} boundary {index} point sequence mismatch",
                oracle.name, piece.id
            );
            assert_eq!(
                actual_tension, oracle_tension,
                "{} piece {} boundary {index} tension mismatch",
                oracle.name, piece.id
            );
        }
        let expected_intakes = oracle_piece
            .dart_intakes
            .iter()
            .map(|oracle_segment| {
                canonical_segment_name(&canonical, &oracle.definition, oracle_segment).to_string()
            })
            .collect::<Vec<_>>();
        let expected_folds = oracle_piece
            .dart_folds
            .iter()
            .map(|oracle_segment| {
                canonical_segment_name(&canonical, &oracle.definition, oracle_segment).to_string()
            })
            .collect::<Vec<_>>();
        assert_eq!(piece.dart_intakes, expected_intakes);
        assert_eq!(piece.dart_folds, expected_folds);

        validate_piece_closure(&canonical, &evaluation, piece, oracle.tolerance_mm).unwrap_or_else(
            |error| panic!("{} piece {} is not closed: {error}", oracle.name, piece.id),
        );
        let polygon =
            piece_boundary_polygon(&canonical, &evaluation, piece).unwrap_or_else(|error| {
                panic!(
                    "{} piece {} boundary failed: {error}",
                    oracle.name, piece.id
                )
            });
        let centroid = piece_centroid(&canonical, &evaluation, piece).unwrap_or_else(|error| {
            panic!(
                "{} piece {} centroid failed: {error}",
                oracle.name, piece.id
            )
        });
        let allowance = compute_seam_allowance_boundary(&canonical, &evaluation, piece)
            .unwrap_or_else(|error| {
                panic!(
                    "{} piece {} seam allowance failed: {error}",
                    oracle.name, piece.id
                )
            });
        let oracle_geometry = &oracle.raw["expectedPieces"][piece.id.as_str()];
        compare_vec2_array(
            &format!("{} piece {} boundary", oracle.name, piece.id),
            &polygon,
            oracle_geometry["boundary"]
                .as_array()
                .expect("piece boundary oracle"),
            oracle.tolerance_mm,
        );
        assert_vec2_close(
            &format!("{} piece {} centroid", oracle.name, piece.id),
            centroid,
            vec2_json(&oracle_geometry["centroid"]),
            oracle.tolerance_mm,
        );
        // Dart-slit pieces intentionally diverge from the Matilda oracle in
        // their straight seam segments: the oracle encodes the centroid-
        // heuristic outward bug (allowance segments crossing into fabric at
        // dart slits) that issue #40 fixed. Curved-edge allowances are
        // unaffected and still compared below; the corrected straight-segment
        // output is pinned exactly in `seam_allowance_corrected.rs`.
        // See docs/cad-modernization/seam-allowance-adversarial-catalog.md.
        let dart_slit_divergence = matches!(
            piece.id.as_str(),
            "bodice-front" | "trouser-front" | "trouser-back"
        );
        if !dart_slit_divergence {
            let expected_segments = oracle_geometry["seamAllowance"]["segments"]
                .as_array()
                .expect("seam segment oracle");
            assert_eq!(
                allowance.segments.len(),
                expected_segments.len(),
                "{} piece {} seam segment count mismatch",
                oracle.name,
                piece.id
            );
            for (index, (actual, expected)) in
                allowance.segments.iter().zip(expected_segments).enumerate()
            {
                let context = format!("{} piece {} seam segment {index}", oracle.name, piece.id);
                assert_vec2_close(
                    &format!("{context}.a"),
                    actual.a,
                    vec2_json(&expected["a"]),
                    oracle.tolerance_mm,
                );
                assert_vec2_close(
                    &format!("{context}.b"),
                    actual.b,
                    vec2_json(&expected["b"]),
                    oracle.tolerance_mm,
                );
            }
        }
        compare_cubics(
            &format!("{} piece {} seam curves", oracle.name, piece.id),
            &allowance.curves,
            oracle_geometry["seamAllowance"]["curves"]
                .as_array()
                .expect("seam curve oracle"),
            oracle.tolerance_mm,
        );
    }
}

fn canonical(source: &str) -> PatternDefinition {
    serde_json::from_str(source).expect("canonical definition must deserialize")
}

#[test]
fn skirt_size12_metric_matches_matilda_oracle() {
    check_canonical(SKIRT, SKIRT_ORACLE);
}

#[test]
fn bodice_size12_metric_matches_matilda_oracle() {
    check_canonical(BODICE, BODICE_ORACLE);
}

#[test]
fn trouser_size12_metric_matches_matilda_oracle() {
    check_canonical(TROUSER, TROUSER_ORACLE);
}

#[test]
fn bodice_size12_imperial_matches_matilda_oracle() {
    check_canonical(BODICE, BODICE_IMPERIAL_ORACLE);
}

#[test]
fn petite_skirt_regenerates_from_alternate_measurements() {
    check_canonical(SKIRT, PETITE_SKIRT_ORACLE);
}

#[test]
fn canonical_assets_have_schema_metadata_roles_and_no_ops() {
    for source in [SKIRT, BODICE, TROUSER] {
        let definition = canonical(source);
        validate_definition(&definition).expect("canonical definition must validate");
        assert_eq!(definition.schema_version, 1);
        assert_eq!(definition.meta.source.as_deref(), Some("internal"));
        assert!(definition.meta.tags.contains(&"block".to_string()));
        assert!(definition.ops.is_empty());
        assert!(definition.parameters.values().any(|parameter| {
            parameter.kind == pattern_schema::ParameterKind::Construction
                && parameter.default_mm.is_some()
        }));
        assert!(definition
            .parameters
            .values()
            .any(|parameter| parameter.kind == pattern_schema::ParameterKind::Derived));
        assert!(definition
            .points
            .values()
            .any(|point| !point.roles.is_empty()));
        assert!(definition
            .segments
            .values()
            .any(|segment| !segment.roles.is_empty()));
        assert!(definition
            .curves
            .values()
            .any(|curve| !curve.roles.is_empty()));
        assert!(!definition
            .segments
            .keys()
            .any(|name| name.starts_with("segment s")));
        assert!(!definition
            .curves
            .keys()
            .any(|name| name.starts_with("curve c")));
    }
}

#[test]
fn bodice_size_banding_is_live_schema_data() {
    let definition = canonical(BODICE);
    let oracle = parse_oracle(BODICE_ORACLE);
    for (size_index, back_inset, front_inset, cf_raise) in [
        (12.0, 25.0, 20.0, 0.0),
        (15.0, 30.0, 25.0, 2.5),
        (21.0, 35.0, 30.0, 17.5),
    ] {
        let mut overrides = oracle.measurements.clone();
        overrides.insert("sizeIndex".to_string(), size_index);
        let evaluation = evaluate_pattern(
            &definition,
            &EvaluationOptions {
                units: UnitSystem::Metric,
                overrides,
                ..EvaluationOptions::default()
            },
        )
        .expect("banded bodice must evaluate");
        assert_eq!(evaluation.parameters["backArmscyeInset"], back_inset);
        assert_eq!(evaluation.parameters["frontArmscyeInset"], front_inset);
        assert_eq!(evaluation.parameters["cfRaise"], cf_raise);
        let expected_back_x = evaluation.parameters["backArmX"] + back_inset;
        let expected_front_x = evaluation.points["22"].x - front_inset;
        assert!((evaluation.points["Back Armscye Inset"].x - expected_back_x).abs() < 1e-9);
        assert!((evaluation.points["Front Armscye Inset"].x - expected_front_x).abs() < 1e-9);
    }
}

#[test]
fn trouser_size_banding_is_live_schema_data() {
    let definition = canonical(TROUSER);
    let oracle = parse_oracle(TROUSER_ORACLE);
    for (size_index, front_inset, back_inset, knee_ease) in [
        (12.0, 30.0, 42.5, 13.0),
        (15.0, 32.5, 45.0, 15.0),
        (21.0, 35.0, 47.5, 17.0),
    ] {
        let mut overrides = oracle.measurements.clone();
        overrides.insert("sizeIndex".to_string(), size_index);
        let evaluation = evaluate_pattern(
            &definition,
            &EvaluationOptions {
                units: UnitSystem::Metric,
                overrides,
                ..EvaluationOptions::default()
            },
        )
        .expect("banded trouser must evaluate");
        assert_eq!(evaluation.parameters["frontInset"], front_inset);
        assert_eq!(evaluation.parameters["backInset"], back_inset);
        assert_eq!(evaluation.parameters["kneeEase"], knee_ease);
        let expected_front_x = evaluation.points["5"].x - front_inset;
        let expected_back_x = evaluation.points["16"].x - back_inset;
        assert!((evaluation.points["Front Fly Inset"].x - expected_front_x).abs() < 1e-9);
        assert!((evaluation.points["Back Fork Inset"].x - expected_back_x).abs() < 1e-9);
    }
}

#[test]
fn malformed_or_wrong_version_canonical_json_fails_cleanly() {
    assert!(serde_json::from_str::<PatternDefinition>("{").is_err());
    assert!(
        serde_json::from_str::<PatternDefinition>(r#"{"schemaVersion":"wrong","meta":null}"#)
            .is_err()
    );
    let mut definition = canonical(SKIRT);
    definition.schema_version = 2;
    assert!(validate_definition(&definition).is_err());
}

#[test]
fn dangling_layers_points_entities_and_invalid_banding_fail_validation() {
    let mut bad_layer = canonical(SKIRT);
    bad_layer.points.get_mut("CB Waist").unwrap().layer = "missing".to_string();
    assert!(validate_definition(&bad_layer).is_err());

    let mut bad_endpoint = canonical(SKIRT);
    bad_endpoint
        .segments
        .get_mut("centre back seam")
        .unwrap()
        .from = "missing point".to_string();
    assert!(validate_definition(&bad_endpoint).is_err());

    let mut bad_piece_entity = canonical(SKIRT);
    bad_piece_entity.pieces[0].dart_intakes[0] = "missing segment".to_string();
    assert!(validate_definition(&bad_piece_entity).is_err());

    let mut bad_banding = canonical(BODICE);
    bad_banding
        .parameters
        .get_mut("backArmscyeInset")
        .unwrap()
        .expr = Some("select(sizeIndex > 20, 35".to_string());
    assert!(validate_definition(&bad_banding).is_err());

    let mut bad_curve = canonical(SKIRT);
    bad_curve
        .curves
        .get_mut("back waist")
        .unwrap()
        .through
        .truncate(1);
    assert!(validate_definition(&bad_curve).is_err());
}

#[test]
fn non_closed_canonical_piece_geometry_is_rejected() {
    let mut definition = canonical(SKIRT);
    if let EdgeRef::InlinePoints { points, .. } = &mut definition.pieces[0].boundary[1].edge {
        points[0] = "CB Waist".to_string();
    } else {
        panic!("test requires an inline boundary edge");
    }
    assert!(evaluate_pattern(&definition, &EvaluationOptions::default()).is_err());
}

#[test]
fn oracle_topology_mismatch_fails_instead_of_being_skipped() {
    let canonical_definition = canonical(SKIRT);
    let mut oracle_definition = parse_oracle(SKIRT_ORACLE).definition;
    oracle_definition
        .segments
        .get_mut("segment s39")
        .unwrap()
        .from = "CF Waist".to_string();
    let result = std::panic::catch_unwind(|| {
        canonical_segment_name(&canonical_definition, &oracle_definition, "segment s39")
    });
    assert!(result.is_err());
}

#[test]
fn canonical_tests_use_committed_data_without_process_or_typescript_dependency() {
    let test_source = include_str!("canonical_definitions.rs");
    let process_execution = ["Command::", "new"].concat();
    assert!(!test_source.contains(&process_execution));
    let vite_node = ["vite", "-node"].concat();
    let js_test_runner = ["vi", "test"].concat();
    assert!(!test_source.contains(&vite_node));
    assert!(!test_source.contains(&js_test_runner));
    for source in [SKIRT, BODICE, TROUSER] {
        assert!(!source.contains("matilda-v1-oracle-extraction"));
    }
}

#[test]
fn canonical_defaults_match_the_registry_reference_body() {
    // Since the measurement registry reconciliation (#42), canonical body
    // defaults ARE the registry reference body — one reconciled synthetic
    // reference across all garments, ending the historical per-garment
    // divergence (hip 960/920/940). The Matilda oracle bodies remain
    // per-garment and are validated with explicit oracle measurements in
    // the oracle comparison tests above; geometric validity of the
    // registry body itself is proven in the registry test suite.
    let registry = pattern_kernel::registry::measurement_registry();
    for source in [SKIRT, BODICE, TROUSER] {
        let definition = canonical(source);
        for (key, parameter) in &definition.parameters {
            if parameter.kind != pattern_schema::ParameterKind::Body {
                continue;
            }
            let entry = registry
                .entry(key)
                .unwrap_or_else(|| panic!("canonical body key {key} has no registry entry"));
            assert_eq!(
                parameter.default_mm,
                Some(entry.synthetic_default_mm),
                "canonical default for {key} diverges from the registry reference body"
            );
        }
    }
}
