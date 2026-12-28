mod support;

use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions};
use pattern_kernel::geometry::catmull_rom_to_cubics;
use pattern_kernel::pieces::{
    compute_seam_allowance_boundary, piece_boundary_polygon, piece_centroid, validate_piece_closure,
};
use pattern_schema::{PatternDefinition, Point};
use serde_json::Value;
use support::{
    assert_vec2_close, compare_cubics, compare_vec2_array, parse_oracle as parse_fixture, vec2_json,
};

fn check_fixture(source: &str) -> support::Oracle {
    let fixture = parse_fixture(source);
    let evaluation = evaluate_pattern(
        &fixture.definition,
        &EvaluationOptions {
            units: fixture.units,
            overrides: fixture.measurements.clone(),
            ..EvaluationOptions::default()
        },
    )
    .unwrap_or_else(|error| panic!("{} failed to evaluate: {error}", fixture.name));

    assert_eq!(
        evaluation.points.len(),
        fixture.expected_points.len(),
        "{} point count mismatch",
        fixture.name
    );
    for (name, expected) in &fixture.expected_points {
        let actual = evaluation
            .points
            .get(name)
            .unwrap_or_else(|| panic!("{} missing evaluated point {name}", fixture.name));
        let dx = (actual.x - expected.x).abs();
        let dy = (actual.y - expected.y).abs();
        assert!(
            dx <= fixture.tolerance_mm && dy <= fixture.tolerance_mm,
            "{} point {name}: expected ({}, {}), got ({}, {}); delta ({dx}, {dy})",
            fixture.name,
            expected.x,
            expected.y,
            actual.x,
            actual.y
        );
    }

    let expected_curves = fixture.raw["expectedCurves"]
        .as_object()
        .expect("expectedCurves object");
    assert_eq!(
        fixture.definition.curves.len(),
        expected_curves.len(),
        "{} curve count mismatch",
        fixture.name
    );
    for (id, curve) in &fixture.definition.curves {
        let through = curve
            .through
            .iter()
            .map(|point| {
                *evaluation
                    .points
                    .get(point)
                    .unwrap_or_else(|| panic!("{} missing curve point {point}", fixture.name))
            })
            .collect::<Vec<_>>();
        let actual = catmull_rom_to_cubics(&through, curve.tension)
            .unwrap_or_else(|error| panic!("{} curve {id} failed: {error}", fixture.name));
        compare_cubics(
            &format!("{} curve {id}", fixture.name),
            &actual,
            expected_curves[id]["cubics"]
                .as_array()
                .expect("curve oracle cubics"),
            fixture.tolerance_mm,
        );
    }

    let mut length_definition = fixture.definition.clone();
    let mut length_probes = Vec::new();
    let probe_layer = length_definition.layers[0].id.clone();
    for (entity, spans) in fixture.raw["expectedLengths"]
        .as_object()
        .expect("expectedLengths object")
    {
        for span in spans.as_array().expect("length oracle spans") {
            let from = span["from"].as_str().expect("length from point");
            let to = span["to"].as_str().expect("length to point");
            let probe = format!("__len oracle {entity} {from} {to}");
            length_definition.points.insert(
                probe.clone(),
                Point {
                    layer: probe_layer.clone(),
                    x: format!("len(\"{entity}\", \"{from}\", \"{to}\")"),
                    y: "0".to_string(),
                    roles: vec![],
                },
            );
            length_probes.push((
                probe,
                span["lengthMm"].as_f64().expect("length oracle value"),
                format!("{} length {entity} {from}->{to}", fixture.name),
            ));
        }
    }
    let length_evaluation = evaluate_pattern(
        &length_definition,
        &EvaluationOptions {
            units: fixture.units,
            overrides: fixture.measurements.clone(),
            ..EvaluationOptions::default()
        },
    )
    .unwrap_or_else(|error| panic!("{} length probes failed: {error}", fixture.name));
    for (probe, expected, context) in length_probes {
        let actual = length_evaluation.points[probe.as_str()].x;
        assert!(
            (actual - expected).abs() <= fixture.tolerance_mm,
            "{context}: expected {expected}, got {actual}"
        );
    }

    for piece in &fixture.definition.pieces {
        validate_piece_closure(
            &fixture.definition,
            &evaluation,
            piece,
            fixture.tolerance_mm,
        )
        .unwrap_or_else(|error| {
            panic!("{} piece {} is not closed: {error}", fixture.name, piece.id)
        });
        let polygon = piece_boundary_polygon(&fixture.definition, &evaluation, piece)
            .unwrap_or_else(|error| {
                panic!(
                    "{} piece {} boundary failed: {error}",
                    fixture.name, piece.id
                )
            });
        let centroid =
            piece_centroid(&fixture.definition, &evaluation, piece).unwrap_or_else(|error| {
                panic!(
                    "{} piece {} centroid failed: {error}",
                    fixture.name, piece.id
                )
            });
        let allowance = compute_seam_allowance_boundary(&fixture.definition, &evaluation, piece)
            .unwrap_or_else(|error| {
                panic!(
                    "{} piece {} seam allowance failed: {error}",
                    fixture.name, piece.id
                )
            });
        let oracle = &fixture.raw["expectedPieces"][piece.id.as_str()];
        compare_vec2_array(
            &format!("{} piece {} boundary", fixture.name, piece.id),
            &polygon,
            oracle["boundary"]
                .as_array()
                .expect("piece boundary oracle"),
            fixture.tolerance_mm,
        );
        assert_vec2_close(
            &format!("{} piece {} centroid", fixture.name, piece.id),
            centroid,
            vec2_json(&oracle["centroid"]),
            fixture.tolerance_mm,
        );
        // Same documented dart-slit divergence exemption as
        // canonical_definitions.rs: the oracle encodes the pre-fix
        // centroid-heuristic bug at dart slits (issue #40); corrected
        // straight-segment output is pinned in seam_allowance_corrected.rs.
        let dart_slit_divergence = matches!(
            piece.id.as_str(),
            "bodice-front" | "trouser-front" | "trouser-back"
        );
        if !dart_slit_divergence {
            let expected_segments = oracle["seamAllowance"]["segments"]
                .as_array()
                .expect("seam segment oracle");
            assert_eq!(
                allowance.segments.len(),
                expected_segments.len(),
                "{} piece {} seam segment count mismatch",
                fixture.name,
                piece.id
            );
            for (index, (actual, expected)) in
                allowance.segments.iter().zip(expected_segments).enumerate()
            {
                let context = format!("{} piece {} seam segment {index}", fixture.name, piece.id);
                assert_vec2_close(
                    &format!("{context}.a"),
                    actual.a,
                    vec2_json(&expected["a"]),
                    fixture.tolerance_mm,
                );
                assert_vec2_close(
                    &format!("{context}.b"),
                    actual.b,
                    vec2_json(&expected["b"]),
                    fixture.tolerance_mm,
                );
            }
        }
        compare_cubics(
            &format!("{} piece {} seam curves", fixture.name, piece.id),
            &allowance.curves,
            oracle["seamAllowance"]["curves"]
                .as_array()
                .expect("seam curve oracle"),
            fixture.tolerance_mm,
        );
    }
    fixture
}

#[test]
fn skirt_size12_metric_matches_matilda_oracle() {
    check_fixture(include_str!("fixtures/skirt-size12-metric.json"));
}

#[test]
fn bodice_size12_metric_matches_matilda_oracle() {
    check_fixture(include_str!("fixtures/bodice-size12-metric.json"));
}

#[test]
fn trouser_size12_metric_matches_matilda_oracle() {
    check_fixture(include_str!("fixtures/trouser-size12-metric.json"));
}

#[test]
fn bodice_size12_imperial_matches_matilda_oracle() {
    check_fixture(include_str!("fixtures/bodice-size12-imperial.json"));
}

#[test]
fn petite_skirt_regenerates_instead_of_replaying_size12() {
    let petite = check_fixture(include_str!("fixtures/skirt-petite-metric.json"));
    let size12 = parse_fixture(include_str!("fixtures/skirt-size12-metric.json"));
    assert_ne!(
        petite.expected_points["CB Hip"].y,
        size12.expected_points["CB Hip"].y
    );
    assert_eq!(petite.expected_points["CB Hip"].y, 190.0);
    assert_eq!(size12.expected_points["CB Hip"].y, 206.0);
}

#[test]
fn malformed_fixture_json_fails_deserialization() {
    let result =
        serde_json::from_str::<Value>(r#"{"name":"bad","definition":{"schemaVersion":"wrong"}}"#);
    assert!(result.is_ok());
    let value = result.unwrap();
    assert!(serde_json::from_value::<PatternDefinition>(value["definition"].clone()).is_err());
}
